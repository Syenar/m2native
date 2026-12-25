//! The in-game camera, read statically from render.dll (`xRender::eCamera`),
//! app.dll (`xSceneControl::eCameraControl`) and Majesty2.exe (the M2 camera
//! control, `M2CameraControl.cpp`). See docs/render/camera.md.
//!
//! The camera orbits a target point: the eye sits `distance` away, raised by
//! the view angle (`pitch`) and turned by `yaw`. Every frame the M2 rule ties
//! the pitch to the zoom, the target is clamped to the map and lifted to the
//! highest ground around the eye. The game computes on the x87 stack and
//! rounds to f32 only when it stores; this code computes in f64 and rounds at
//! the same stores.
//!
//! Matrices follow glam (`clip = proj * view * p`, depth 0..1). They are the
//! transposes of the game's row-vector matrices, so `to_cols_array()` lists
//! the game's 16 floats in its memory order.

// The negated and split compares keep the game's NaN paths.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::manual_range_contains)]

use glam::{Mat4, Vec3, Vec4};

/// The settings file, run by `exec "camera"` in m2startup.con.
pub const CAMERA_CON: &str = "interface/cs/camera.con";

/// Field of view of `cameraPerspective`, 65 degrees (render.dll 0x100607c0).
pub const FOV: f32 = f32::from_bits(0x3f91_361e);

/// The game's pi/2, 1.5707964 (render.dll 0x10066324).
const HALF_PI: f64 = f32::from_bits(0x3fc9_0fdb) as f64;
/// One degree (Majesty2.exe 0x9b56c0, app.dll 0x1000dac0).
const DEGREE: f64 = f32::from_bits(0x3c8e_fa35) as f64;
/// Middle-drag turn per pixel, 0.2 degrees (app.dll 0x1001b4d4).
const DRAG_TURN: f64 = f32::from_bits(0x3b64_c388) as f64;
/// Depth bias unit, 1/65535 (render.dll 0x10066338).
const BIAS_UNIT: f64 = f32::from_bits(0x3780_0080) as f64;
/// Squared length under which a direction falls back to +Z (render.dll 0x1009274c).
const TINY: f64 = f32::from_bits(0x2edb_e6fe) as f64;
/// How close |dir.z| must come to 1 for a straight-down view (render.dll 0x10066330).
const VERTICAL: f64 = f32::from_bits(0x33d6_bf95) as f64;
/// Tolerance of the M2 pitch rule (Majesty2.exe 0x88eb90).
const RULE_EPS: f64 = 1e-5_f32 as f64;
/// Below this pitch (10 degrees) the near plane may come in to 0.4 (render.dll 0x10066344).
const LOW_PITCH: f32 = f32::from_bits(0x3e32_b8c2);
/// The clamp box without `cam_clip` or a clipper (app.dll 0x1000e020).
const NO_CLIPPER: [f32; 4] = [-30000.0, -30000.0, 30000.0, 30000.0];

/// The `cam_*` console variables. `Default` is what the game runs with:
/// camera.con as shipped over the engine defaults. Angles are radians.
#[derive(Debug, Clone, PartialEq)]
pub struct CameraConfig {
    /// `cam_type`: "m2" picks the Majesty 2 controller, the only one here.
    pub kind: String,
    /// `cam_clip` (app.dll): clamp pitch and zoom to the limits below, clamp
    /// the target to the map, run the M2 rule and lift.
    pub clip: bool,
    /// `cam_viewAngleMin`/`Max`: hard pitch limits.
    pub view_angle_min: f32,
    pub view_angle_max: f32,
    /// `cam_viewAngleMinA`/`MinB`: the pitch band at `distance_min`.
    pub view_angle_min_a: f32,
    pub view_angle_min_b: f32,
    /// `cam_viewAngleMaxA`/`MaxB`: the pitch band at `distance_max`.
    pub view_angle_max_a: f32,
    pub view_angle_max_b: f32,
    /// `cam_distanceMin`/`Max`: zoom limits.
    pub distance_min: f32,
    pub distance_max: f32,
    pub invert_mouse_wheel: bool,
    /// `cam_mapShuffleTime`: seconds per 100 units of a minimap jump (not
    /// implemented here). `cam_mapLiftingTime` is read by nothing.
    pub map_shuffle_time: f32,
    pub map_lifting_time: f32,
    /// `cam_keybScroll*`: the key scroll ramp, in centiseconds and world
    /// units per centisecond.
    pub keyb_scroll_delay: f32,
    pub keyb_scroll_max_speed: f32,
    pub keyb_scroll_acceleration: f32,
    /// `cam_mouseScroll*`: the screen-edge scroll ramp (not implemented here).
    pub mouse_scroll_delay: f32,
    pub mouse_scroll_max_speed: f32,
    pub mouse_scroll_acceleration: f32,
    /// `cam_enableWASD`/`cam_enableArrows`: which keys scroll. The caller maps
    /// keys for [`GameCamera::set_scroll_keys`].
    pub enable_wasd: bool,
    pub enable_arrows: bool,
    /// `cam_wndOutScrollZone`: edge-scroll zone in pixels (not implemented).
    pub wnd_out_scroll_zone: i32,
    /// `cam_liftAuto`: the engine's own autolifting (app.dll, not implemented).
    /// When off, the M2 lift runs instead (Majesty2.exe 0x4cb730); of the
    /// `cam_lift*` values it reads only `lift_radius`.
    pub lift_auto: bool,
    pub lift_acceleration: f32,
    /// `cam_liftRadius`: scale of the sampled disc around the eye (radius 5 at 1).
    pub lift_radius: f32,
    pub lift_steady_up: f32,
    pub lift_steady_down: f32,
    pub lift_speed: f32,
    /// `cam_shake` (app.dll): shake effects (not implemented).
    pub shake: bool,
}

impl Default for CameraConfig {
    fn default() -> Self {
        CameraConfig {
            kind: "m2".into(),
            view_angle_min: 0.6,
            view_angle_max: 1.0,
            view_angle_min_a: 0.6,
            view_angle_min_b: 0.87,
            view_angle_max_a: 0.8,
            view_angle_max_b: 1.0,
            distance_min: 18.0,
            distance_max: 50.0,
            invert_mouse_wheel: false,
            map_shuffle_time: 0.5,
            map_lifting_time: 2.0,
            keyb_scroll_delay: 0.5,
            keyb_scroll_max_speed: 1.0,
            keyb_scroll_acceleration: 0.04,
            mouse_scroll_delay: 0.02,
            mouse_scroll_max_speed: 0.2,
            mouse_scroll_acceleration: 0.2,
            lift_auto: false,
            lift_acceleration: 0.08,
            lift_radius: 1.0,
            lift_steady_up: 0.2,
            lift_steady_down: 0.2,
            lift_speed: 1.0,
            ..CameraConfig::engine_defaults()
        }
    }
}

impl CameraConfig {
    /// The values the variables are registered with, before camera.con runs
    /// (app.dll 0x1001882f-0x10018a8f, Majesty2.exe 0x85e844-0x85ed04). The
    /// pitch bands are in degrees here, which the M2 reset expects. `cam_type`
    /// is registered as "m2" (Majesty2.exe 0x85ed30); `cam_invertMouseWheel`
    /// copies app.dll's flag at startup, whose initial value was not traced.
    pub fn engine_defaults() -> Self {
        CameraConfig {
            kind: "m2".into(),
            clip: true,
            view_angle_min: f32::from_bits(0x3db2_b8c2),
            view_angle_max: f32::from_bits(0x3fbd_e44e),
            view_angle_min_a: 5.0,
            view_angle_min_b: 5.0,
            view_angle_max_a: 85.0,
            view_angle_max_b: 85.0,
            distance_min: 2.5,
            distance_max: 50.0,
            invert_mouse_wheel: false,
            map_shuffle_time: 0.5,
            map_lifting_time: 2.0,
            keyb_scroll_delay: 1.0,
            keyb_scroll_max_speed: 1.5,
            keyb_scroll_acceleration: 0.01,
            mouse_scroll_delay: 0.1,
            mouse_scroll_max_speed: 1.5,
            mouse_scroll_acceleration: 0.1,
            enable_wasd: true,
            enable_arrows: true,
            wnd_out_scroll_zone: 5,
            lift_auto: true,
            lift_acceleration: 0.015,
            lift_radius: 0.075,
            lift_steady_up: 2.5,
            lift_steady_down: 2.5,
            lift_speed: 1.0,
            shake: true,
        }
    }

    /// The engine defaults with the game's camera.con applied, or `Default`
    /// when the file cannot be read.
    pub fn load(vfs: &m2_vfs::Vfs) -> Self {
        match vfs.read(CAMERA_CON) {
            Ok(src) => {
                let mut cfg = CameraConfig::engine_defaults();
                cfg.apply_con(&src);
                cfg
            }
            Err(_) => CameraConfig::default(),
        }
    }

    /// Runs the `name value` (or `name=value`) lines of a .con file. `;`
    /// starts a comment; unknown names and other commands are skipped.
    pub fn apply_con(&mut self, src: &[u8]) {
        for line in String::from_utf8_lossy(src).lines() {
            let line = strip_comment(line).trim();
            let Some(i) = line.find(|c: char| c.is_whitespace() || c == '=') else { continue };
            let value = line[i..].trim_start_matches(|c: char| c.is_whitespace() || c == '=');
            self.set(&line[..i], value.trim().trim_matches('"'));
        }
    }

    /// Sets one variable by its console name (any case); false when the name
    /// is not a camera variable or the value does not parse.
    pub fn set(&mut self, name: &str, value: &str) -> bool {
        // The console reads numbers as doubles; stores round them to f32.
        let num = value.parse::<f64>().ok();
        let flag = match value {
            "true" => Some(true),
            "false" => Some(false),
            _ => num.map(|v| v != 0.0),
        };
        let f = |slot: &mut f32| num.map(|v| *slot = v as f32).is_some();
        let b = |slot: &mut bool| flag.map(|v| *slot = v).is_some();
        match name.to_ascii_lowercase().as_str() {
            "cam_type" => {
                self.kind = value.to_string();
                true
            }
            "cam_clip" => b(&mut self.clip),
            "cam_viewanglemin" => f(&mut self.view_angle_min),
            "cam_viewanglemax" => f(&mut self.view_angle_max),
            "cam_viewanglemina" => f(&mut self.view_angle_min_a),
            "cam_viewangleminb" => f(&mut self.view_angle_min_b),
            "cam_viewanglemaxa" => f(&mut self.view_angle_max_a),
            "cam_viewanglemaxb" => f(&mut self.view_angle_max_b),
            "cam_distancemin" => f(&mut self.distance_min),
            "cam_distancemax" => f(&mut self.distance_max),
            "cam_invertmousewheel" => b(&mut self.invert_mouse_wheel),
            "cam_mapshuffletime" => f(&mut self.map_shuffle_time),
            "cam_mapliftingtime" => f(&mut self.map_lifting_time),
            "cam_keybscrolldelay" => f(&mut self.keyb_scroll_delay),
            "cam_keybscrollmaxspeed" => f(&mut self.keyb_scroll_max_speed),
            "cam_keybscrollacceleration" => f(&mut self.keyb_scroll_acceleration),
            "cam_mousescrolldelay" => f(&mut self.mouse_scroll_delay),
            "cam_mousescrollmaxspeed" => f(&mut self.mouse_scroll_max_speed),
            "cam_mousescrollacceleration" => f(&mut self.mouse_scroll_acceleration),
            "cam_enablewasd" => b(&mut self.enable_wasd),
            "cam_enablearrows" => b(&mut self.enable_arrows),
            "cam_wndoutscrollzone" => num.map(|v| self.wnd_out_scroll_zone = v as i32).is_some(),
            "cam_liftauto" => b(&mut self.lift_auto),
            "cam_liftacceleration" => f(&mut self.lift_acceleration),
            "cam_liftradius" => f(&mut self.lift_radius),
            "cam_liftsteadyup" => f(&mut self.lift_steady_up),
            "cam_liftsteadydown" => f(&mut self.lift_steady_down),
            "cam_liftspeed" => f(&mut self.lift_speed),
            "cam_shake" => b(&mut self.shake),
            _ => false,
        }
    }

    /// The M2 pitch band `[viewA, viewB]` at a zoom distance, after the rule's
    /// clamps to the hard limits (Majesty2.exe 0x4cb380). Out of range
    /// distances use the rule's fallback of 80% zoom.
    pub fn pitch_band(&self, distance: f32) -> (f32, f32) {
        let ((_, a), (_, b)) = self.band(self.lerp_coeff(distance).unwrap_or(0.8_f32 as f64));
        (a, b)
    }

    /// Where `distance` sits between the zoom limits; None outside 0..=1
    /// ("m2 camera: lerp coeff s is bad").
    fn lerp_coeff(&self, distance: f32) -> Option<f64> {
        let lo = self.distance_min as f64;
        let s = (distance as f64 - lo) / (self.distance_max as f64 - lo);
        if s < 0.0 || s > 1.0 {
            None
        } else {
            Some(s)
        }
    }

    /// viewA and viewB at lerp coefficient `s`, each as the x87 value and its
    /// f32 store, with the rule's three clamps in the game's order.
    fn band(&self, s: f64) -> ((f64, f32), (f64, f32)) {
        let (min_a, min_b) = (self.view_angle_min_a as f64, self.view_angle_min_b as f64);
        let (max_a, max_b) = (self.view_angle_max_a as f64, self.view_angle_max_b as f64);
        let mut a = (max_a - min_a) * s + min_a;
        let mut a32 = a as f32;
        let mut b = min_b + (max_b - min_b) * s;
        let mut b32 = b as f32;
        if b < a {
            a32 = b32;
            b = b32 as f64;
            a = b;
        }
        if a < self.view_angle_min as f64 {
            a32 = self.view_angle_min;
            a = a32 as f64;
            b = b32 as f64;
        }
        if (self.view_angle_max as f64) < b {
            b32 = self.view_angle_max;
            b = b32 as f64;
            a = a32 as f64;
        }
        ((a, a32), (b, b32))
    }
}

fn strip_comment(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => return &line[..i],
            _ => {}
        }
    }
    line
}

/// What bounds the near and far planes: the eCamera heights (+0x20, +0x1c)
/// and the haze end when the haze is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZRange {
    /// `MinHeight`: 0 until a heightmap lowers it.
    pub min_height: f32,
    /// `MaxHeight`: 25.6 until a heightmap raises it.
    pub max_height: f32,
    /// `haze.end` (render.dll 0x10092f68) while the haze is enabled; far is
    /// cut to it. eHaze::Update (render.dll 0x1004bb30) sets it to the haze's
    /// minimum end times its scale plus max(0, distance - 100).
    pub haze_end: Option<f32>,
}

impl Default for ZRange {
    fn default() -> Self {
        ZRange { min_height: 0.0, max_height: 25.6, haze_end: None }
    }
}

impl ZRange {
    /// Widen for a heightmap's lowest and highest points, as
    /// `eLand::UpdateCameraByHeightmap` does (scene.dll 0x100a4490).
    pub fn include_heightmap(&mut self, min: f32, max: f32) {
        let lo = (min as f64 - 0.25) as f32;
        if !(self.min_height <= lo) {
            self.min_height = lo;
        }
        if self.max_height < max {
            self.max_height = max;
        }
    }
}

/// The game camera: `cameraPerspective` driven by the M2 controller.
///
/// The public fields are the eCamera state (`pitch` is its view angle) and
/// may be set directly; the next call rebuilds from them, as the game's
/// setters do.
#[derive(Debug, Clone)]
pub struct GameCamera {
    pub cfg: CameraConfig,
    /// The point the camera orbits (eCamera +0x2c, `Position`).
    pub target: Vec3,
    /// Turn about +Z (eCamera +0x10). At 0 the eye is on the +Y side of the target.
    pub yaw: f32,
    /// View angle above the ground plane (eCamera +0x0c).
    pub pitch: f32,
    /// Eye to target (eCamera +0x18).
    pub distance: f32,
    /// Field of view (eCamera +0x14), horizontal at 4:3 with `widescreen`.
    pub fov: f32,
    /// `WideScreenCorrect` (eCamera +0x3a), on for `cameraPerspective`: the
    /// vertical field of view stays that of `fov` at 4:3.
    pub widescreen: bool,
    built: Built,
    rule: Rule,
    pitch_drag: Average3,
    yaw_drag: Average3,
    keys: [i32; 2],
    key_speed: f32,
    key_timer: f32,
    lift: Vec<[f32; 2]>,
}

/// eCamera state after its last `Update` (render.dll 0x10021180): the inputs
/// it used and the eye (`Origin`, +0x3c) and right axis it produced.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Built {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
    eye: Vec3,
    right: Vec3,
}

/// The M2 rule's memory (Majesty2.exe controller +0x5c; the constructor
/// 0x4cc790 sets -1, -1, true, 0, the reset handler 0x4cc180 sets the init
/// flag to `cam_clip`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rule {
    angle: f32,
    dist: f32,
    init: bool,
    alpha: f32,
}

impl GameCamera {
    /// A camera as constructed: eCamera defaults (pitch 35 degrees, distance
    /// 100, render.dll 0x10020c90) with the 65 degree `cameraPerspective`.
    pub fn new(cfg: CameraConfig) -> Self {
        let zero = Built { target: Vec3::ZERO, yaw: 0.0, pitch: 0.0, distance: 0.0, eye: Vec3::ZERO, right: Vec3::X };
        let mut cam = GameCamera {
            rule: Rule { angle: -1.0, dist: -1.0, init: true, alpha: 0.0 },
            cfg,
            target: Vec3::ZERO,
            yaw: 0.0,
            pitch: f32::from_bits(0x3f1c_61aa),
            distance: 100.0,
            fov: FOV,
            widescreen: true,
            built: zero,
            pitch_drag: Average3::new(),
            yaw_drag: Average3::new(),
            keys: [0, 0],
            key_speed: 0.0,
            key_timer: 0.0,
            lift: lift_volume(),
        };
        cam.rebuild();
        cam
    }

    /// A new game's start (`SetDefaultCameraPosition`, Majesty2.exe 0x4cbdf0):
    /// the M2 reset, the target on the castle's `door_p` bone (else the
    /// castle), yaw `acos(|dy| / |castle - door|)`, then `Rotate(0.001, 0.001)`,
    /// which clamps the pitch. The next `update` settles at the start state
    /// (distance 43.6, pitch 0.76 with the shipped settings). The mouse drag
    /// filters restart, as on the scene-init event.
    pub fn start_at(&mut self, castle: Vec3, door: Option<Vec3>) {
        self.pitch_drag = Average3::new();
        self.yaw_drag = Average3::new();
        self.reset_rule(false);
        match door {
            Some(p) => {
                self.target = p;
                let d = [castle.x as f64 - p.x as f64, castle.y as f64 - p.y as f64, castle.z as f64 - p.z as f64];
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                // The game divides by zero here when the bone sits on the castle origin.
                if len > 0.0 {
                    self.yaw = (d[1] * (1.0 / len)).abs().acos() as f32;
                }
            }
            None => self.target = castle,
        }
        self.rotate(0.001, 0.001);
    }

    /// One mouse-wheel event (`OnScroll`, app.dll 0x10005260): `notches` > 0
    /// rolls forward and zooms in by 2.5 a notch, 7.5 with Ctrl, 0.5 with Shift
    /// (Ctrl wins). The game ignores the wheel while the middle button is held.
    pub fn zoom_wheel(&mut self, notches: i32, ctrl: bool, shift: bool) {
        if notches == 0 {
            return;
        }
        let step = if ctrl {
            7.5
        } else if shift {
            0.5
        } else {
            2.5
        };
        let sign = if self.cfg.invert_mouse_wheel { -1.0 } else { 1.0 };
        self.zoom((sign * -(notches as f64) * step) as f32);
    }

    /// A middle-button drag of (dx, dy) pixels since the last mouse move
    /// (`Scene_MouseMove`, app.dll 0x10005e30). Each axis runs through a
    /// 3-sample moving average, then 0.2 degrees a pixel: dragging right
    /// lowers the yaw, dragging down raises the pitch.
    pub fn rotate_pixels(&mut self, dx: f32, dy: f32) {
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        let pitch = self.pitch_drag.push((dy as f64 * DRAG_TURN) as f32);
        let yaw = self.yaw_drag.push((dx as f64 * DRAG_TURN) as f32);
        self.rotate(pitch, yaw);
    }

    /// The scroll keys held for the following updates (Majesty2.exe 0x4cb950):
    /// `forward` > 0 for Up/W, < 0 for Down/S; `right` > 0 for Right/D, < 0
    /// for Left/A. The caller honours `enable_arrows` and `enable_wasd`.
    pub fn set_scroll_keys(&mut self, forward: i32, right: i32) {
        self.keys = [forward.signum(), right.signum()];
    }

    /// One frame of the M2 controller (Majesty2.exe 0x4cbfb0): key scroll,
    /// the pitch rule, the clamp to `bounds` (the user clipper's camera rect
    /// min x, min y, max x, max y; ±30000 when None), the lift, then the
    /// pitch from the rule. `dt_cs` is wall-clock centiseconds (at most 50);
    /// `ground` is `Waterize(LandAltitude(x, y))`.
    pub fn update(&mut self, dt_cs: f32, ground: &dyn Fn(f32, f32) -> f32, bounds: Option<[f32; 4]>) {
        self.sync();
        self.scroll_keys(dt_cs);
        let pitch = self.pitch_rule();

        // eCameraControl::Update (app.dll 0x1000e020); edge scroll, follow
        // and the minimap move integrator are not implemented.
        let b = if self.cfg.clip { bounds.unwrap_or(NO_CLIPPER) } else { NO_CLIPPER };
        let x = clamp_box(self.target.x, b[0], b[2]);
        let y = clamp_box(self.target.y, b[1], b[3]);
        if x != self.target.x || y != self.target.y {
            self.target.x = x;
            self.target.y = y;
            self.rebuild();
        }

        // Majesty2.exe 0x4cb730: around the eye of the last rebuild.
        if self.cfg.clip && !self.cfg.lift_auto {
            let h = depth(&self.lift, self.built.eye, self.cfg.lift_radius, ground);
            if h != self.target.z {
                self.target.z = h;
                self.rebuild();
            }
        }

        self.pitch = pitch;
        self.rebuild();
    }

    /// The eye position for the current state.
    pub fn eye(&self) -> Vec3 {
        self.orbit().0
    }

    /// Where the pitch sits in the M2 band, 0 at viewA (the rule's alpha).
    pub fn band_alpha(&self) -> f32 {
        self.rule.alpha
    }

    /// The view matrix (`BuildView`, render.dll 0x10020f00): `LookAtLH` from
    /// the eye to the target with +Z up.
    pub fn view(&self) -> Mat4 {
        let (eye, roll) = self.orbit();
        look_at(eye, self.target, roll).matrix()
    }

    /// The projection for a `width` x `height` viewport with its near and far
    /// planes (`BuildZRange` 0x10020960 and `BuildProjection` 0x10020810 in
    /// render.dll), without depth bias.
    pub fn projection(&self, width: u32, height: u32, z: &ZRange) -> (Mat4, f32, f32) {
        let (near, far) = self.z_range(self.target.z, z, 0.0, 0.0);
        (self.perspective(width, height, near, far), near, far)
    }

    /// The water reflection camera's view (`eCamera::MakeReflective`,
    /// render.dll 0x10021a40, set up by scene.dll 0x100a00c0 with the plane
    /// z = `water_z`): the view of the world mirrored in the plane, which
    /// flips the winding of every triangle.
    pub fn reflected_view(&self, water_z: f32) -> Mat4 {
        let v = self.view();
        let (z, t) = (v.z_axis, v.w_axis);
        let w2 = 2.0 * water_z as f64;
        let row = |zc: f32, tc: f32| (w2 * zc as f64 + tc as f64) as f32;
        Mat4::from_cols(v.x_axis, v.y_axis, -z, Vec4::new(row(z.x, t.x), row(z.y, t.y), row(z.z, t.z), 1.0))
    }

    /// The reflection camera's projection: the main one with near 0.5 and far
    /// at the haze end (scene.dll 0x100a00c0). Without haze the far plane is
    /// computed as usual, from the mirrored target height.
    pub fn reflection_projection(&self, width: u32, height: u32, z: &ZRange, water_z: f32) -> (Mat4, f32, f32) {
        let target_z = (2.0 * water_z as f64 - self.target.z as f64) as f32;
        let (near, far) = self.z_range(target_z, z, 0.5, z.haze_end.unwrap_or(0.0));
        (self.perspective(width, height, near, far), near, far)
    }

    /// Rebuild if the public fields changed since the last rebuild, as the
    /// game's setters would have.
    fn sync(&mut self) {
        let b = &self.built;
        if b.target != self.target || b.yaw != self.yaw || b.pitch != self.pitch || b.distance != self.distance {
            self.rebuild();
        }
    }

    /// eCamera::Update: the eye and the view axes the controller reads back.
    fn rebuild(&mut self) {
        let (eye, roll) = self.orbit();
        let right = look_at(eye, self.target, roll).right;
        self.built = Built { target: self.target, yaw: self.yaw, pitch: self.pitch, distance: self.distance, eye, right };
    }

    /// The eye and roll of eCamera::Update (render.dll 0x10021180): the eye
    /// is `target + distance * (sin yaw cos pitch, cos yaw cos pitch, sin pitch)`
    /// from f32 sines and cosines of pi/2 - yaw and pi/2 - pitch. The roll is
    /// -yaw only when looking straight down.
    fn orbit(&self) -> (Vec3, f32) {
        let a = (HALF_PI - self.yaw as f64) as f32 as f64;
        let b = (HALF_PI - self.pitch as f64) as f32 as f64;
        let (sb, cb) = (b.sin() as f32 as f64, b.cos() as f32 as f64);
        let (sa, ca) = (a.sin() as f32 as f64, a.cos() as f32 as f64);
        let d = self.distance as f64;
        let t = self.target;
        let e = [t.x as f64 + ca * sb * d, t.y as f64 + sa * sb * d, t.z as f64 + d * cb];
        let eye = Vec3::new(e[0] as f32, e[1] as f32, e[2] as f32);
        let dv = [t.x as f64 - e[0], t.y as f64 - e[1], t.z as f64 - e[2]];
        let l2 = dv[0] * dv[0] + dv[1] * dv[1] + dv[2] * dv[2];
        let dz = if TINY < l2 { dv[2] * (1.0 / l2.sqrt()) } else { 1.0 };
        let roll = if (dz.abs() - 1.0).abs() <= VERTICAL { -self.yaw } else { 0.0 };
        (eye, roll)
    }

    /// `SetDefaultCameraPosition`'s reset (Majesty2.exe 0x4cb2a0): alpha 0.5,
    /// distance at 80% of the zoom range and a pitch at 80% of the band
    /// midpoints, the bands read as degrees. With camera.con's radian bands
    /// that pitch is 0.015, which the next rotate or rule clamps.
    fn reset_rule(&mut self, rebuild: bool) {
        let c = &self.cfg;
        let deg = |v: f32| (v as f64 * DEGREE) as f32 as f64;
        let (min_a, min_b) = (deg(c.view_angle_min_a), deg(c.view_angle_min_b));
        let (max_a, max_b) = (deg(c.view_angle_max_a), deg(c.view_angle_max_b));
        let eighty = 0.8_f32 as f64;
        let lo = (min_b - min_a) * 0.5 + min_a;
        let hi = (max_b - max_a) * 0.5 + max_a;
        let angle = ((hi - lo) * eighty + lo) as f32;
        let dist = ((c.distance_max as f64 - c.distance_min as f64) * eighty + c.distance_min as f64) as f32;
        self.rule.alpha = 0.5;
        self.rule.angle = angle;
        self.rule.dist = dist;
        self.distance = dist;
        self.pitch = angle;
        if rebuild {
            self.rebuild();
        }
    }

    /// The M2 rule (Majesty2.exe 0x4cb380): the pitch band [viewA, viewB]
    /// slides with the zoom. Zooming keeps the pitch at the same place in the
    /// band (alpha); turning the pitch clamps it into the band and moves alpha.
    fn pitch_rule(&mut self) -> f32 {
        let (va, mut d) = (self.pitch, self.distance);
        if !self.cfg.clip {
            self.rule.init = false;
            return va;
        }
        if !self.rule.init {
            // Restored-camera flag (controller +0xa0) not modelled: always resets.
            self.rule.init = true;
            self.reset_rule(true);
            return self.pitch;
        }
        let close = |a: f32, b: f32| (a as f64 - b as f64).abs() <= RULE_EPS;
        if close(self.rule.dist, d) && close(self.rule.angle, va) {
            return va;
        }
        let s = match self.cfg.lerp_coeff(d) {
            Some(s) => s,
            None => {
                let c = &self.cfg;
                let span = (c.distance_max as f64 - c.distance_min as f64) as f32;
                d = (span as f64 * 0.8_f32 as f64 + c.distance_min as f64) as f32;
                self.rule.dist = d;
                self.distance = d; // under DisableUpdate: no rebuild
                0.8_f32 as f64
            }
        };
        let ((a, a32), (b, b32)) = self.cfg.band(s);
        if (a - b).abs() <= RULE_EPS {
            self.rule.alpha = 0.0;
            self.rule.dist = d;
            self.rule.angle = a as f32;
            return a as f32;
        }
        let out = if !close(self.rule.dist, d) {
            if !close(self.rule.angle, va) {
                // Zoomed and turned in one frame: keep the pitch this time.
                va
            } else {
                self.rule.dist = clamp(d, self.cfg.distance_min, self.cfg.distance_max);
                ((b32 as f64 - a32 as f64) * self.rule.alpha as f64 + a32 as f64) as f32
            }
        } else {
            let p = clamp(va, a32, b32);
            let alpha = (p as f64 - a32 as f64) / (b32 as f64 - a32 as f64);
            self.rule.alpha = alpha as f32;
            if !(0.0..=1.0).contains(&alpha) {
                // "m2 camera: lerp coeff alpha is bad"
                self.rule.alpha = if self.rule.alpha >= 0.0 { 1.0 } else { 0.0 };
            }
            p
        };
        self.rule.angle = out;
        out
    }

    /// `eCameraControl::Rotate` (app.dll 0x1000dac0): yaw minus, pitch plus,
    /// the pitch clamped to the hard limits (1 to 90 degrees without `clip`).
    fn rotate(&mut self, pitch_delta: f32, yaw_delta: f32) {
        let yaw = (self.yaw as f64 - yaw_delta as f64) as f32;
        let va = (self.pitch as f64 + pitch_delta as f64) as f32;
        let (lo, hi) =
            if self.cfg.clip { (self.cfg.view_angle_min, self.cfg.view_angle_max) } else { (DEGREE as f32, HALF_PI as f32) };
        self.yaw = yaw;
        self.pitch = if va < lo {
            lo
        } else if hi < va {
            hi
        } else {
            va
        };
        self.rebuild();
    }

    /// `eCameraControl::Zoom` (app.dll 0x1000da20).
    fn zoom(&mut self, delta: f32) {
        let d = (self.distance as f64 + delta as f64) as f32;
        let c = &self.cfg;
        self.distance = if !c.clip {
            if d < 0.5 {
                0.5
            } else {
                d
            }
        } else if d < c.distance_min {
            c.distance_min
        } else if d <= c.distance_max {
            d
        } else {
            c.distance_max
        };
        self.rebuild();
    }

    /// Key scroll (Majesty2.exe 0x4cb950), moving the target without a
    /// rebuild: forward is right x Z on the ground, right the view's right
    /// axis, both from the last rebuild. The speed ramps after the delay.
    fn scroll_keys(&mut self, dt: f32) {
        let [fwd, side] = self.keys;
        let (speed, dt) = (self.key_speed as f64, dt as f64);
        let r = self.built.right;
        let t = &mut self.target;
        let mut moved = false;
        if fwd != 0 {
            let c = [r.y as f64, -(r.x as f64), 0.0];
            let l2 = c[0] * c[0] + c[1] * c[1];
            let k = 1.0 / l2.sqrt();
            let f = if l2 <= TINY { [0.0, 0.0] } else { [c[0] * k, c[1] * k] };
            let m = [(f[0] * speed * dt) as f32, (f[1] * speed * dt) as f32];
            t.x = (t.x as f64 + fwd as f64 * m[0] as f64) as f32;
            t.y = (t.y as f64 + fwd as f64 * m[1] as f64) as f32;
            moved = true;
        }
        if side != 0 {
            let m = [(speed * r.x as f64 * dt) as f32, (r.y as f64 * speed * dt) as f32];
            t.x = (t.x as f64 + side as f64 * m[0] as f64) as f32;
            t.y = (t.y as f64 + side as f64 * m[1] as f64) as f32;
            moved = true;
        }
        let c = &self.cfg;
        if !moved {
            self.key_speed = 0.0;
            self.key_timer = 0.0;
        } else if self.key_timer < c.keyb_scroll_delay {
            self.key_timer = (self.key_timer as f64 + dt) as f32;
        } else if self.key_speed < c.keyb_scroll_max_speed {
            let s = (c.keyb_scroll_acceleration as f64 * dt + speed) as f32;
            self.key_speed = if c.keyb_scroll_max_speed < s { c.keyb_scroll_max_speed } else { s };
        }
    }

    /// BuildZRange (render.dll 0x10020960): near is the depth where the
    /// frustum's lower edge meets z = `max_height`, far where its upper edge
    /// meets z = `min_height`, taking the edges at fov / 2 (wider than the
    /// true vertical half-angle). Near is at least 5 (0.4 when close in or
    /// low), far at most distance + 5000 and the haze end. Non-zero
    /// overrides replace either plane and switch the haze cut off.
    fn z_range(&self, target_z: f32, z: &ZRange, near_override: f32, far_override: f32) -> (f32, f32) {
        let hf = self.fov as f64 * 0.5;
        let va = self.pitch as f64;
        let d = self.distance as f64;
        let eye_z = va.sin() * d + target_z as f64;
        let c = HALF_PI - va;
        let mut near = ((eye_z - z.max_height as f64) / (c - hf).cos() * hf.cos()) as f32;
        let mut far = ((eye_z - z.min_height as f64) / (c + hf).cos() * hf.cos()) as f32;
        let floor = if 25.0 > self.distance || LOW_PITCH > self.pitch { 0.4 } else { 5.0 };
        if floor > near {
            near = floor;
        }
        let cap = d + 5000.0;
        if !(0.0 < far) || !(near < far) || cap < far as f64 {
            far = cap as f32;
        }
        if far_override != 0.0 {
            far = far_override;
        }
        if near_override != 0.0 {
            near = near_override;
        }
        if far_override == 0.0 && near_override == 0.0 {
            if let Some(end) = z.haze_end {
                if end < far {
                    far = end;
                }
            }
        }
        (near, far)
    }

    /// BuildProjection (render.dll 0x10020810): D3D `PerspectiveFovLH` laid
    /// out by hand. With `widescreen` the horizontal half-angle tangent is
    /// 0.75 * aspect * tan(fov / 2), so the vertical one is 0.75 * tan(fov / 2)
    /// at any aspect.
    fn perspective(&self, width: u32, height: u32, near: f32, far: f32) -> Mat4 {
        let (w, h) = (width.max(1) as f32 as f64, height.max(1) as f32 as f64);
        let t = (self.fov as f64 * 0.5).tan();
        let f = if self.widescreen { (w * 0.75 / h * w) / (w / t) } else { t };
        let inv = 1.0 / f;
        let q = far as f64 / (far as f64 - near as f64);
        Mat4::from_cols(
            Vec4::new(inv as f32, 0.0, 0.0, 0.0),
            Vec4::new(0.0, (w / h * inv) as f32, 0.0, 0.0),
            Vec4::new(0.0, 0.0, q as f32, 1.0),
            Vec4::new(0.0, 0.0, (-(q * near as f64)) as f32, 0.0),
        )
    }
}

/// `proj` with a layer's depth bias (`SetDepthBias`, render.dll 0x10020e90,
/// applied in BuildProjection): NDC depth moves by -bias / 65535
/// (`r_scaleBias` 1, `r_useDepthBias` 0).
pub fn depth_bias(proj: Mat4, bias: f32) -> Mat4 {
    if bias == 0.0 {
        return proj;
    }
    let tz = (-(bias as f64 * BIAS_UNIT)) as f32 as f64;
    let mut m = proj;
    for col in [&mut m.x_axis, &mut m.y_axis, &mut m.z_axis, &mut m.w_axis] {
        col.z = (col.z as f64 + col.w as f64 * tz) as f32;
    }
    m
}

/// `v` into [lo, hi] as Majesty2.exe 0x421350 does it: lo wins when v is not
/// above it, v wins when hi is NaN.
fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if !(lo < v) {
        lo
    } else if hi.is_nan() || hi > v {
        v
    } else {
        hi
    }
}

/// The clipper clamp of app.dll 0x1000e020.
fn clamp_box(v: f32, lo: f32, hi: f32) -> f32 {
    if lo <= v {
        if v <= hi {
            v
        } else {
            hi
        }
    } else {
        lo
    }
}

/// The view axes of the look-at (render.dll 0x10020460).
struct Basis {
    right: Vec3,
    up: Vec3,
    dir: Vec3,
    t: Vec3,
}

impl Basis {
    fn matrix(&self) -> Mat4 {
        let (r, u, d, t) = (self.right, self.up, self.dir, self.t);
        Mat4::from_cols(
            Vec4::new(r.x, u.x, d.x, 0.0),
            Vec4::new(r.y, u.y, d.y, 0.0),
            Vec4::new(r.z, u.z, d.z, 0.0),
            Vec4::new(t.x, t.y, t.z, 1.0),
        )
    }
}

fn unit(v: [f64; 3], fallback: Vec3) -> Vec3 {
    let l2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if l2 <= TINY {
        return fallback;
    }
    let k = 1.0 / l2.sqrt();
    Vec3::new((v[0] * k) as f32, (v[1] * k) as f32, (v[2] * k) as f32)
}

fn cross(a: Vec3, b: Vec3) -> [f64; 3] {
    let (a, b) = ([a.x as f64, a.y as f64, a.z as f64], [b.x as f64, b.y as f64, b.z as f64]);
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a.x as f64 * b.x as f64 + a.y as f64 * b.y as f64 + a.z as f64 * b.z as f64
}

/// D3DXMatrixLookAtLH with +Z up (render.dll 0x10020460): right = Z x dir,
/// up = dir x right. Looking straight down, right starts as +X and turns by
/// -roll about the view direction (0x10021f10).
fn look_at(eye: Vec3, target: Vec3, roll: f32) -> Basis {
    let dir = unit([target.x as f64 - eye.x as f64, target.y as f64 - eye.y as f64, target.z as f64 - eye.z as f64], Vec3::Z);
    let flat = !(((dir.z as f64).abs() - 1.0).abs() <= VERTICAL);
    let mut right = if flat { unit(cross(Vec3::Z, dir), Vec3::Z) } else { Vec3::X };
    if roll != 0.0 {
        right = turn(right, dir, roll);
    }
    let up = unit(cross(dir, right), Vec3::Z);
    let t = Vec3::new(-dot(right, eye) as f32, -dot(up, eye) as f32, -dot(dir, eye) as f32);
    Basis { right, up, dir, t }
}

/// Row vector `v` times the axis-angle matrix of render.dll 0x10021f10.
fn turn(v: Vec3, axis: Vec3, angle: f32) -> Vec3 {
    let (c, s) = ((angle as f64).cos() as f32 as f64, (angle as f64).sin() as f32 as f64);
    let k = 1.0 - c;
    let (x, y, z) = (axis.x as f64, axis.y as f64, axis.z as f64);
    let m = [
        x * x * k + c,
        y * x * k - s * z,
        y * s + z * x * k,
        s * z + y * x * k,
        y * y * k + c,
        z * y * k - x * s,
        z * x * k - y * s,
        x * s + z * y * k,
        c + z * z * k,
    ]
    .map(|e| e as f32 as f64);
    let (a, b, d) = (v.x as f64, v.y as f64, v.z as f64);
    Vec3::new(
        (a * m[0] + b * m[3] + d * m[6]) as f32,
        (a * m[1] + b * m[4] + d * m[7]) as f32,
        (a * m[2] + b * m[5] + d * m[8]) as f32,
    )
}

/// The sample points of `eAutoLiftingVolume` (app.dll 0x1000e390): rings
/// i = 0..=5 of radius i, ring i holding the j < 29 * i/5 + 1 points at
/// angles 2 pi j / n. 95 points; z is unused.
fn lift_volume() -> Vec<[f32; 2]> {
    let fifth = 0.2_f32 as f64;
    let two_pi = f32::from_bits(0x40c9_0fdb) as f64;
    let mut points = Vec::with_capacity(95);
    for i in 0..=5 {
        let f = i as f64 * fifth;
        let n = 29.0 * f + 1.0;
        if !(n > 0.0) {
            continue;
        }
        let step = (1.0 / n) as f32 as f64;
        let r = (5.0 * f) as f32 as f64;
        let mut j = 0;
        while (j as f64) < n as f32 as f64 {
            let a = (j as f64 * step * two_pi) as f32 as f64;
            let (s, c) = (a.sin() as f32 as f64, a.cos() as f32 as f64);
            points.push([(c * r) as f32, (r * s) as f32]);
            j += 1;
        }
    }
    points
}

/// `eAutoLiftingVolume::Depth` (app.dll 0x1000dd20): the highest ground
/// under the scaled points around `eye`.
fn depth(points: &[[f32; 2]], eye: Vec3, radius: f32, ground: &dyn Fn(f32, f32) -> f32) -> f32 {
    let r = radius as f64;
    let mut h = -1e38_f32;
    for p in points {
        let g = ground((eye.x as f64 + p[0] as f64 * r) as f32, (p[1] as f64 * r + eye.y as f64) as f32);
        if h < g {
            h = g;
        }
    }
    h
}

/// The mouse drag filter of app.dll 0x10006de0: a moving average of the last
/// three samples. The first sample after a restart passes through and fills
/// the window. The game restarts it only on scene init and teardown, so it
/// carries over between drags.
#[derive(Debug, Clone, Copy)]
struct Average3 {
    avg: f32,
    window: [f32; 3],
    oldest: usize,
    fresh: bool,
}

impl Average3 {
    fn new() -> Self {
        Average3 { avg: 0.0, window: [0.0; 3], oldest: 0, fresh: true }
    }

    fn push(&mut self, x: f32) -> f32 {
        if self.fresh {
            *self = Average3 { avg: x, window: [x; 3], oldest: 0, fresh: false };
            return x;
        }
        self.avg = ((x as f64 - self.window[self.oldest] as f64) / 3.0 + self.avg as f64) as f32;
        self.window[self.oldest] = x;
        self.oldest = (self.oldest + 1) % 3;
        self.avg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(_: f32, _: f32) -> f32 {
        0.0
    }

    fn started() -> GameCamera {
        let mut cam = GameCamera::new(CameraConfig::default());
        cam.start_at(Vec3::new(100.0, 100.0, 2.0), Some(Vec3::new(103.0, 96.0, 2.0)));
        cam.update(1.0, &flat, None);
        cam
    }

    fn close(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    fn mat_close(a: Mat4, b: Mat4, tol: f32) -> bool {
        a.to_cols_array().iter().zip(b.to_cols_array()).all(|(x, y)| (x - y).abs() <= tol)
    }

    #[test]
    fn start_state() {
        let cam = started();
        // (50 - 18) * 0.8f + 18 is a tie that rounds to even: 43.59999847.
        assert_eq!(cam.distance.to_bits(), 0x422e_6666);
        assert!(close(cam.pitch, 0.76, 1e-6), "pitch {}", cam.pitch);
        assert_eq!(cam.band_alpha(), 0.0);
        // acos(|dy| / |castle - door|) = acos(0.8), less the 0.001 of Rotate.
        assert!(close(cam.yaw, (0.8_f64.acos() - 0.001) as f32, 1e-6), "yaw {}", cam.yaw);
        assert_eq!(cam.target, Vec3::new(103.0, 96.0, 0.0), "lifted to the flat ground");
        let e = cam.eye() - cam.target;
        assert!(close(e.length(), cam.distance, 1e-4));
        assert!(close(e.z, cam.distance * cam.pitch.sin(), 1e-4));
        assert!(e.x > 0.0 && e.y > 0.0, "eye on the +x +y side: {e}");
        // Already settled: another frame changes nothing.
        let mut again = cam.clone();
        again.update(1.0, &flat, None);
        assert_eq!((again.pitch, again.distance, again.target), (cam.pitch, cam.distance, cam.target));
    }

    #[test]
    fn rule_init_flag_starts_set() {
        // The M2 constructor (Majesty2.exe 0x4cc790) stores 1, not cam_clip.
        let cfg = CameraConfig { clip: false, ..CameraConfig::default() };
        let mut cam = GameCamera::new(cfg);
        assert!(cam.rule.init);
        // Without cam_clip the first rule call clears it and keeps the pitch.
        let pitch = cam.pitch;
        assert_eq!(cam.pitch_rule(), pitch);
        assert!(!cam.rule.init);
    }

    #[test]
    fn unstarted_camera_settles_too() {
        let mut cam = GameCamera::new(CameraConfig::default());
        cam.update(1.0, &flat, None);
        assert_eq!(cam.distance, 43.6);
        assert!(close(cam.pitch, 0.76, 1e-6));
    }

    #[test]
    fn near_far_worked_example() {
        let mut cam = GameCamera::new(CameraConfig::default());
        cam.pitch = 0.76;
        cam.distance = 43.6;
        let (_, near, far) = cam.projection(1024, 768, &ZRange::default());
        assert_eq!(near, 5.0, "geometric near 3.86 is raised to 5");
        assert!(close(far, 132.234, 0.01), "far {far}");
        let haze = ZRange { haze_end: Some(90.0), ..ZRange::default() };
        assert_eq!(cam.projection(1024, 768, &haze).2, 90.0);
        cam.distance = 20.0;
        assert_eq!(cam.projection(1024, 768, &ZRange::default()).1, 0.4, "close in, near may be 0.4");
    }

    #[test]
    fn one_wheel_notch() {
        let mut cam = started();
        cam.zoom_wheel(1, false, false);
        assert_eq!(cam.distance, 41.1);
        cam.update(1.0, &flat, None);
        let (a, _) = cam.cfg.pitch_band(41.1);
        assert_eq!(cam.pitch, a, "alpha 0 keeps the pitch at viewA");
        assert!(close(a, 0.744375, 1e-6));
        cam.zoom_wheel(-1, true, false);
        assert_eq!(cam.distance, 48.6);
        cam.zoom_wheel(-1, false, true);
        assert_eq!(cam.distance, 49.1);
        cam.zoom_wheel(-3, false, false);
        assert_eq!(cam.distance, 50.0);
        cam.zoom_wheel(40, false, false);
        assert_eq!(cam.distance, 18.0);
        cam.cfg.invert_mouse_wheel = true;
        cam.zoom_wheel(1, false, false);
        assert_eq!(cam.distance, 20.5);
    }

    #[test]
    fn pitch_band_follows_zoom() {
        let cfg = CameraConfig::default();
        let (a, b) = cfg.pitch_band(18.0);
        assert!(close(a, 0.6, 1e-6) && close(b, 0.87, 1e-6), "{a} {b}");
        let (a, b) = cfg.pitch_band(50.0);
        assert!(close(a, 0.8, 1e-6) && close(b, 1.0, 1e-6), "{a} {b}");
        let (a, b) = cfg.pitch_band(43.6);
        assert!(close(a, 0.76, 1e-6) && close(b, 0.974, 1e-6), "{a} {b}");
    }

    #[test]
    fn drag_turns_and_rule_moves_alpha() {
        let mut cam = started();
        let (a, b) = cam.cfg.pitch_band(cam.distance);
        // 30 px down: pitch +6 degrees, then the averaged 0 px samples decay.
        cam.rotate_pixels(0.0, 30.0);
        let k = DRAG_TURN as f32;
        assert!(close(cam.pitch, a + 30.0 * k, 1e-6));
        cam.rotate_pixels(0.0, 1e-9);
        assert!(close(cam.pitch, a + 50.0 * k, 1e-5), "second sample averages to 20 px");
        cam.update(1.0, &flat, None);
        let alpha = (cam.pitch - a) / (b - a);
        assert!(close(cam.band_alpha(), alpha, 1e-5) && cam.band_alpha() > 0.0);
        // Zooming now keeps alpha.
        cam.zoom_wheel(2, false, false);
        cam.update(1.0, &flat, None);
        let (a2, b2) = cam.cfg.pitch_band(cam.distance);
        assert!(close(cam.pitch, a2 + (b2 - a2) * alpha, 1e-5));
        // Dragging right lowers the yaw. On a fresh filter the first sample
        // passes through and a repeat keeps the average.
        let mut cam = started();
        let yaw = cam.yaw;
        cam.rotate_pixels(10.0, 0.0);
        assert!(close(cam.yaw, yaw - 10.0 * k, 1e-6));
        cam.rotate_pixels(10.0, 0.0);
        assert!(close(cam.yaw, yaw - 20.0 * k, 1e-6));
    }

    #[test]
    fn moving_average() {
        let mut f = Average3::new();
        assert_eq!(f.push(30.0), 30.0);
        assert_eq!(f.push(0.0), 20.0);
        assert_eq!(f.push(0.0), 10.0);
        assert_eq!(f.push(0.0), 0.0);
        assert_eq!(f.push(3.0), 1.0);
    }

    #[test]
    fn look_at_matches_lookat_lh() {
        // Hand case: eye (0, 10, 10) looking at the origin.
        let b = look_at(Vec3::new(0.0, 10.0, 10.0), Vec3::ZERO, 0.0);
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let want = Mat4::from_cols(
            Vec4::new(1.0, 0.0, 0.0, 0.0),
            Vec4::new(0.0, -s, -s, 0.0),
            Vec4::new(0.0, s, -s, 0.0),
            Vec4::new(0.0, 0.0, 200.0_f32.sqrt(), 1.0),
        );
        assert!(mat_close(b.matrix(), want, 1e-6), "{:?}", b.matrix());
        for (yaw, pitch, d) in [(0.0, 0.76, 43.6), (0.6425, 0.6, 18.0), (2.5, 1.0, 50.0), (-1.2, 0.3, 7.0)] {
            let mut cam = GameCamera::new(CameraConfig::default());
            (cam.target, cam.yaw, cam.pitch, cam.distance) = (Vec3::new(12.0, -40.0, 3.5), yaw, pitch, d);
            let lh = Mat4::look_at_lh(cam.eye(), cam.target, Vec3::Z);
            assert!(mat_close(cam.view(), lh, 1e-4), "yaw {yaw}");
            let p = cam.view().transform_point3(cam.target);
            assert!(close(p.x, 0.0, 1e-4) && close(p.y, 0.0, 1e-4) && close(p.z, d, 1e-4));
        }
    }

    #[test]
    fn straight_down_keeps_the_right_axis() {
        let mut cam = GameCamera::new(CameraConfig { clip: false, ..CameraConfig::default() });
        (cam.yaw, cam.pitch) = (0.7, HALF_PI as f32);
        let r = cam.view().row(0);
        assert!(close(r.x, 0.7_f32.cos(), 1e-6) && close(r.y, -0.7_f32.sin(), 1e-6), "{r}");
    }

    #[test]
    fn projection_keeps_vertical_fov() {
        let cam = GameCamera::new(CameraConfig::default());
        let z = ZRange::default();
        let (p43, ..) = cam.projection(1024, 768, &z);
        let (p169, ..) = cam.projection(1920, 1080, &z);
        // 2.0929141 (0x4005f24e) at any aspect: vertical fov 51.08 degrees.
        assert_eq!((p43.y_axis.y.to_bits(), p169.y_axis.y.to_bits()), (0x4005_f24e, 0x4005_f24e));
        assert!(close(p43.x_axis.x, 1.569_685_6, 2e-7) && close(p169.x_axis.x, 1.177_264_2, 2e-7));
        let (m, near, far) = cam.projection(1024, 768, &z);
        let lh = Mat4::perspective_lh(2.0 * (1.0 / m.y_axis.y).atan(), 1024.0 / 768.0, near, far);
        assert!(mat_close(m, lh, 1e-5));
        assert_eq!((m.z_axis.w, m.w_axis.w), (1.0, 0.0));
    }

    #[test]
    fn depth_bias_shifts_ndc_depth() {
        let cam = GameCamera::new(CameraConfig::default());
        let (p, ..) = cam.projection(1024, 768, &ZRange::default());
        let b = depth_bias(p, 4.0);
        let v = Vec4::new(1.0, 2.0, 30.0, 1.0);
        let (z0, z1) = ((p * v).z / (p * v).w, (b * v).z / (b * v).w);
        assert!(close(z1 - z0, -4.0 / 65535.0, 5e-7), "{}", z1 - z0);
        assert_eq!(depth_bias(p, 0.0), p);
    }

    #[test]
    fn reflection_mirrors_the_world() {
        let cam = started();
        let w = 1.5;
        let (v, rv) = (cam.view(), cam.reflected_view(w));
        for p in [Vec3::new(100.0, 90.0, 4.0), Vec3::new(80.0, 120.0, -2.0)] {
            let mirrored = Vec3::new(p.x, p.y, 2.0 * w - p.z);
            assert!((rv.transform_point3(p) - v.transform_point3(mirrored)).length() < 1e-4);
        }
        assert!(rv.determinant() < 0.0, "handedness flips");
        let z = ZRange { haze_end: Some(150.0), ..ZRange::default() };
        let (_, near, far) = cam.reflection_projection(1024, 768, &z, w);
        assert_eq!((near, far), (0.5, 150.0));
    }

    #[test]
    fn lift_takes_the_highest_ground_around_the_eye() {
        let mut cam = started();
        let eye = cam.eye();
        let bump = move |x: f32, y: f32| if (x - eye.x).hypot(y - eye.y) < 4.0 { 9.0 } else { 2.0 };
        cam.update(1.0, &bump, None);
        assert_eq!(cam.target.z, 9.0);
        let far_bump = move |x: f32, y: f32| if (x - eye.x - 6.0).hypot(y - eye.y) < 0.5 { 9.0 } else { 2.0 };
        let mut cam = started();
        cam.update(1.0, &far_bump, None);
        assert_eq!(cam.target.z, 2.0, "radius 5 at cam_liftRadius 1");
        let v = lift_volume();
        assert_eq!(v.len(), 95);
        let r = v.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f32::max);
        assert!(close(r, 5.0, 1e-5));
    }

    #[test]
    fn clamp_to_clipper() {
        let mut cam = started();
        cam.target.x = 500.0;
        cam.update(1.0, &flat, Some([0.0, 0.0, 256.0, 256.0]));
        assert_eq!((cam.target.x, cam.target.y), (256.0, 96.0));
    }

    #[test]
    fn key_scroll_ramps_up() {
        let mut cam = started();
        let start = cam.target;
        let fwd = Vec3::new(-cam.yaw.sin(), -cam.yaw.cos(), 0.0);
        cam.set_scroll_keys(1, 0);
        cam.update(1.0, &flat, None); // delay: timer 0 -> 1
        cam.update(1.0, &flat, None); // speed 0 -> 0.04
        assert_eq!(cam.target, start, "no move while the speed is 0");
        cam.update(1.0, &flat, None);
        let moved = cam.target - start;
        assert!((moved - fwd * 0.04).length() < 1e-5, "{moved}");
        for _ in 0..40 {
            cam.update(1.0, &flat, None);
        }
        assert_eq!(cam.key_speed, cam.cfg.keyb_scroll_max_speed);
        let before = cam.target;
        cam.set_scroll_keys(0, -1);
        cam.update(2.0, &flat, None);
        let right = Vec3::new(cam.yaw.cos(), -cam.yaw.sin(), 0.0);
        assert!((cam.target - before + right * 2.0).length() < 1e-4, "left at full speed");
        cam.set_scroll_keys(0, 0);
        cam.update(1.0, &flat, None);
        assert_eq!(cam.key_speed, 0.0);
    }

    /// The real game's ramp held on the Right arrow (r10 recording, the
    /// hook on 0x4cb950's exit, yaw 0.3109): each update moves by the speed
    /// before it times dt along the right axis, then the speed grows by
    /// 0.04 dt to 1 [R].
    #[test]
    fn key_scroll_matches_the_recorded_ramp() {
        let mut cam = started();
        cam.yaw = 0.3109;
        cam.update(1.0, &flat, None);
        cam.set_scroll_keys(0, 1);
        // (dt, speed after, (dx, dy) of the move) as recorded; past the
        // map's edge the game snaps x back to 124.961 before each move, so
        // dx is taken from there.
        let rec: [(f32, f32, Option<(f32, f32)>); 6] = [
            (6.0, 0.0, None),
            (6.6967, 0.267868, Some((0.0, 0.0))),
            (6.626570, 0.532931, Some((1.68993, -0.54306))),
            (6.359340, 0.787304, Some((128.18758 - 124.96100, 164.30157 - 165.33844))),
            (5.307980, 0.999624, None),
            (6.648080, 1.0, Some((131.28792 - 124.96100, 160.98988 - 163.02304))),
        ];
        for (dt, speed, mv) in rec {
            let before = cam.target;
            cam.update(dt, &flat, None);
            assert!((cam.key_speed - speed).abs() < 1e-4, "speed {} vs {speed}", cam.key_speed);
            if let Some((dx, dy)) = mv {
                let d = cam.target - before;
                assert!((d.x - dx).abs() < 2e-3 && (d.y - dy).abs() < 2e-3, "move ({}, {}) vs ({dx}, {dy})", d.x, d.y);
            }
        }
    }

    #[test]
    fn con_lines() {
        let mut cfg = CameraConfig::engine_defaults();
        cfg.apply_con(b"cam_type \"m2\"\n; comment cam_clip 0\ncam_distanceMin 18 ; eighteen\ncam_viewAngleMaxB=1.00\nexec \"x\"\ncam_liftAuto 0\n");
        assert_eq!(cfg.distance_min, 18.0);
        assert_eq!(cfg.view_angle_max_b, 1.0);
        assert!(cfg.clip && !cfg.lift_auto);
        assert!(!cfg.set("cam_nothing", "1") && !cfg.set("cam_distanceMax", "far"));
    }

    #[test]
    fn shipped_camera_con_is_the_default() {
        let found = std::env::current_dir().ok().and_then(|d| m2_vfs::Vfs::find_install(&d).ok()).or_else(|| {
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
            return;
        };
        let vfs = match m2_vfs::Vfs::mount_install(&game, m2_vfs::Edition::Base) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("skipped: {e}");
                return;
            }
        };
        assert!(vfs.exists(CAMERA_CON));
        assert_eq!(CameraConfig::load(&vfs), CameraConfig::default());
    }
}
