//! Sun shadow map after render.dll `xRender::xShadow::xSingle` and the shaders `shadow/sm.hlsl` (casters) and
//! `shadow/receive.inc` (receivers). See docs/render/shadows.md.
//!
//! Matrices are glam column-vector (`clip = m * p`), D3D clip depth 0..1, left-handed world with +Z up. The
//! original multiplies row vectors, so its product `A·B` is `B * A` here. Addresses are render.dll unless marked.

use glam::{Mat4, Vec2, Vec3, Vec4};

/// eShadowType (names at 0x10067044). `xShadow::type` is at 0x10092cf4; the video option "shadow" sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShadowType {
    /// "none" (0).
    None,
    /// "ground_shadowmap" (1): RGBA map, casters write texture alpha, receivers use 1 − alpha.
    Ground,
    /// "cross_shadowmap" (2): depth map, one compare (hardware PCF on the D24X8 path).
    Cross,
    /// "cross_filter_shadowmap" (3): depth map with a 2×2 PCF (FILTER on R32F, hardware on D24X8). Shipped default.
    #[default]
    CrossFilter,
}

impl ShadowType {
    pub fn from_index(i: i32) -> ShadowType {
        match i {
            1 => ShadowType::Ground,
            2 => ShadowType::Cross,
            3 => ShadowType::CrossFilter,
            _ => ShadowType::None,
        }
    }

    pub fn index(self) -> i32 {
        self as i32
    }

    /// Depth-map types (type ≥ 2): CROSS caster shader, CROSS_SHADOW receivers, every receiver-flagged primitive receives.
    pub fn is_depth(self) -> bool {
        matches!(self, ShadowType::Cross | ShadowType::CrossFilter)
    }

    /// FILTER define (type 3, eMaterial::OnShaderInit 0x1001a6f0): 2×2 bilinear PCF.
    pub fn filtered(self) -> bool {
        self == ShadowType::CrossFilter
    }
}

/// eShadowQuality (Majesty2.exe 0x8af104); the options files ship "high".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShadowQuality {
    Off,
    Low,
    Medium,
    #[default]
    High,
    Highest,
}

impl ShadowQuality {
    /// Type and r_shadowSingleSize per quality (Majesty2.exe 0x65f270).
    pub fn preset(self) -> (ShadowType, u32) {
        match self {
            ShadowQuality::Off => (ShadowType::None, 1024),
            ShadowQuality::Low => (ShadowType::Ground, 1024),
            ShadowQuality::Medium => (ShadowType::Ground, 2048),
            ShadowQuality::High => (ShadowType::CrossFilter, 2048),
            ShadowQuality::Highest => (ShadowType::CrossFilter, 4096),
        }
    }
}

/// Shadow cvars and the selected type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowSettings {
    pub kind: ShadowType,
    /// r_shadowSingleSize (int 0x100a5804, static default 1024; the quality preset sets it).
    pub map_size: u32,
    /// r_shadowDistance (0x100a5864, 0.75): shadow far = this × haze end.
    pub distance: f32,
    /// r_texelLengthScale (0x100a5d20, 100): texel-length bias probe, in 1/65535 depth units.
    pub texel_length_scale: f32,
    /// r_shadowSortItems (0x100a5834, on): casters sorted by key, then texture (0x100476c0).
    pub sort_items: bool,
    /// r_tsmMoveTopLine (0x100a5d84, on): trapezoid top line through the nearest point instead of the near edge.
    pub move_top_line: bool,
    /// t_tsmScaleTopLine (0x100a5d54, on): widen the top edge to the near edge length.
    pub scale_top_line: bool,
    /// r_shadowMIP (0x100afe9c, on): caster textures use point mip filtering, else none (SetFiltering 0x10059bd0).
    pub mip: bool,
}

impl ShadowSettings {
    pub fn for_quality(q: ShadowQuality) -> ShadowSettings {
        let (kind, map_size) = q.preset();
        ShadowSettings {
            kind,
            map_size,
            distance: 0.75,
            texel_length_scale: 100.0,
            sort_items: true,
            move_top_line: true,
            scale_top_line: true,
            mip: true,
        }
    }

    /// LOW_RESOLUTION caster define (map below 1024, 0x10046090): doubles the texel length.
    pub fn low_resolution(&self) -> bool {
        self.map_size < 1024
    }

    /// pscShadowBufferSize, PS c10 (0x10043cb0): (size, 1/size, 0, 0).
    pub fn buffer_size(&self) -> Vec4 {
        let s = self.map_size as f32;
        Vec4::new(s, 1.0 / s, 0.0, 0.0)
    }

    /// With haze on, casters must also touch a sphere of this radius (scene.dll 0x1009f960; centre provisional,
    /// main frustum +0x48).
    pub fn caster_radius(&self, haze_end: Option<f32>) -> Option<f32> {
        haze_end.map(|end| self.distance * end)
    }
}

impl Default for ShadowSettings {
    fn default() -> Self {
        ShadowSettings::for_quality(ShadowQuality::High)
    }
}

/// The light eye sits this far from the camera target, against the light (0x100463a0).
pub const LIGHT_EYE_DISTANCE: f32 = 50.0;
/// Trapezoid fit only for camera pitch in (2°, 88°) (0x10067170, 0x10067174); otherwise the box fit.
pub const TSM_PITCH_MIN: f32 = 0.034906585;
pub const TSM_PITCH_MAX: f32 = 1.5358897;
/// Casters and receivers need primitive alpha ≥ 0x33 (AddPrimitive 0x100461f0, Receiver 0x10045db0).
pub const MIN_PRIMITIVE_ALPHA: u8 = 0x33;
/// Caster alpha test: ALPHAREF 0x7f GREATER (0x100436f0); the R32F shader uses clip(a − 0.5).
pub const CASTER_ALPHA_REF: u8 = 0x7f;
pub const CASTER_ALPHA_CLIP: f32 = 0.5;
/// sm.hlsl bias macros; the unconditional redefinitions after `#ifdef CROSS` are the ones compiled.
pub const BIAS_BY_NORMAL: f32 = 0.5;
pub const BIAS_BY_TEXEL_LENGTH: f32 = 1.2;
pub const TEXEL_LENGTH_POWER: f32 = 1.2;
/// Caster depth floor: geometry nearer than the light near plane is flattened onto it (sm.hlsl).
pub const CASTER_MIN_DEPTH: f32 = 1e-5;
/// Shadows are gone at this fraction of the haze end (receive.inc `_FalloffByHaze`).
pub const HAZE_FADE: f32 = 0.75;
/// Light directions shorter than this (squared) become +Z (0x10092d4c).
const DIR_EPS: f32 = 1e-10;
/// Box fit minimum extent and the TSM degeneracy guards (0x100670a4).
const EPS: f32 = 1e-5;

/// Layer descriptions with OPF_SHADOW: their primitives may cast (descs 0x100524c0, 0x10052520, 0x10052550,
/// 0x100525d0, 0x10052710, 0x10052780, water 0x10048080).
pub const CASTER_LAYERS: [&str; 7] = ["entity_opaque", "entity_opaque_biased", "ground", "entity_alphatest", "alpha", "alphazwrite", "water"];
/// Layer descriptions with OPF_SHADOW_RECEIVER: the only receivers of the ground type (0x10052520, 0x10052550,
/// 0x10052640, 0x100526a0).
pub const GROUND_RECEIVER_LAYERS: [&str; 5] = ["entity_opaque_biased", "ground", "groundstatic", "grounddynamic", "grounddecal"];

/// AddPrimitive (0x100461f0): into the map if the layer casts, the primitive's caster flag is on and alpha ≥ 0x33.
pub fn casts(layer_casts: bool, caster_flag: bool, alpha: u8) -> bool {
    layer_casts && caster_flag && alpha >= MIN_PRIMITIVE_ALPHA
}

/// Receiver (0x10045db0): sets P_SHADOW_TYPE (and so the SHADOW define) on a primitive.
pub fn receives(kind: ShadowType, layer_receives: bool, receiver_flag: bool, alpha: u8) -> bool {
    kind != ShadowType::None && receiver_flag && (kind.is_depth() || layer_receives) && alpha >= MIN_PRIMITIVE_ALPHA
}

/// Caster drawn without texture or alpha test (sort key bit 17, 0x100461f0): ground or opaque-biased layer, no
/// texture, or blend mode none.
pub fn caster_opaque(ground_or_biased: bool, has_texture: bool, blend_none: bool) -> bool {
    ground_or_biased || !has_texture || blend_none
}

/// What the camera gives the fit.
#[derive(Clone, Copy, Debug)]
pub struct ShadowView {
    /// look_at_lh view.
    pub view: Mat4,
    /// perspective_lh-style projection without layer depth bias; near and far are read back from it.
    pub proj: Mat4,
    pub eye: Vec3,
    pub target: Vec3,
    /// eCamera +0x20 MinHeight (default 0).
    pub min_height: f32,
    /// eCamera +0x1c MaxHeight (default 25.6).
    pub max_height: f32,
}

/// What the scene gives the fit.
#[derive(Clone, Copy, Debug)]
pub struct ShadowScene<'a> {
    /// Direction the light travels (xLight 2, +0x40), z < 0.
    pub sun_dir: Vec3,
    /// Haze end when haze is on (eHaze +8 at 0x10092f5c, enable 0x10092f84).
    pub haze_end: Option<f32>,
    /// OnSceneInit height (0x100a57d0, from the spatial pyramid root); raises the slab top for depth types.
    /// f32::MIN if unknown.
    pub scene_top: f32,
    /// castingVolumes (0x100a5b5c): ground type only, depth range of the receiving land patches and entities.
    pub casting_volumes: &'a [(Vec3, Vec3)],
}

/// Result of one frame's fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowFrame {
    /// World to light clip (XformMatrix 0x100a5be0); caster VS c9.
    pub light_view_proj: Mat4,
    /// World to (u·w, v·w, z, w) for tex2Dproj; receiver VS c88 (0x100a5c20).
    pub texture_matrix: Mat4,
    /// Caster VS c88: moves a point by r_texelLengthScale/65535 in light depth.
    pub texel_length_tm: Mat4,
    /// Caster VS c3, normalised.
    pub light_dir: Vec3,
    /// True if the trapezoid fit was used, false for the box fit.
    pub trapezoid: bool,
    /// Height slab the fit covered (0x100a54ac, 0x100a54a8).
    pub zmin: f32,
    pub zmax: f32,
    /// Far plane of the camera copy the fit used (0x10043640).
    pub far: f32,
}

/// Builds the light matrix for a frame (0x100463a0 → 0x100445f0 / 0x10044320).
pub fn fit(settings: &ShadowSettings, view: &ShadowView, scene: &ShadowScene) -> ShadowFrame {
    let dir = light_direction(scene.sun_dir);
    let (near, far) = near_far(&view.proj);
    let far = match scene.haze_end {
        Some(end) if settings.distance * end < far => settings.distance * end,
        _ => far,
    };
    let cam_inv = (with_near_far(&view.proj, near, far) * view.view).inverse();
    let light = light_projection(settings.map_size) * light_view(view.target, dir);
    let to = view.target - view.eye;
    let len = to.length();
    let fwd_z = if len > 0.0 { to.z / len } else { -1.0 };
    let pitch = (-fwd_z).clamp(-1.0, 1.0).asin();

    let mut zmin = view.min_height;
    let mut zmax = view.max_height;
    if settings.kind.is_depth() && zmax < scene.scene_top {
        zmax = scene.scene_top;
    }
    // Camera flag +0x84 (BuildXform 0x10020710): the top screen edge looks at or above the horizon, so its far
    // end is the highest frustum point; otherwise the near end is.
    let near_tl = xform(&cam_inv, Vec3::new(-1.0, 1.0, 0.0));
    let far_tl = xform(&cam_inv, Vec3::new(-1.0, 1.0, 1.0));
    let top = if fwd_z.abs() < 0.99 && far_tl.z >= near_tl.z { far_tl } else { near_tl };
    if top.z < zmax {
        zmax = top.z;
    }
    let bottom = xform(&cam_inv, Vec3::new(-1.0, -1.0, 1.0));
    if zmin < bottom.z {
        zmin = bottom.z;
    }

    let in_band = (TSM_PITCH_MIN..=TSM_PITCH_MAX).contains(&pitch);
    let tsm = if in_band { trapezoid_fit(settings, &light, &cam_inv, zmin, zmax, scene) } else { None };
    let trapezoid = tsm.is_some();
    let lvp = tsm.unwrap_or_else(|| box_fit(settings.kind, &light, &cam_inv, zmin, zmax, scene.casting_volumes));
    ShadowFrame {
        light_view_proj: lvp,
        texture_matrix: texture_matrix(lvp),
        texel_length_tm: texel_length_matrix(lvp, settings.texel_length_scale),
        light_dir: dir,
        trapezoid,
        zmin,
        zmax,
        far,
    }
}

/// Normalised light direction, +Z when degenerate (0x100436f0).
pub fn light_direction(d: Vec3) -> Vec3 {
    let l2 = d.length_squared();
    if l2 <= DIR_EPS {
        Vec3::Z
    } else {
        d / l2.sqrt()
    }
}

/// Light view (eCamera::SetView 0x10021030, frame 0x10020460): eye = target − dir·50 looking at target,
/// right = normalize(Z × f), up = f × right; a vertical light uses right = +X.
pub fn light_view(target: Vec3, dir: Vec3) -> Mat4 {
    let eye = target - dir * LIGHT_EYE_DISTANCE;
    let d = target - eye;
    let l2 = d.length_squared();
    let f = if l2 <= DIR_EPS { Vec3::Z } else { d / l2.sqrt() };
    let r = if (f.z.abs() - 1.0).abs() > 1e-7 { Vec3::new(-f.y, f.x, 0.0).normalize() } else { Vec3::X };
    let u = f.cross(r).normalize();
    Mat4::from_cols(
        Vec4::new(r.x, u.x, f.x, 0.0),
        Vec4::new(r.y, u.y, f.y, 0.0),
        Vec4::new(r.z, u.z, f.z, 0.0),
        Vec4::new(-r.dot(eye), -u.dot(eye), -f.dot(eye), 1.0),
    )
}

/// Light ortho (BuildProjection 0x10020810 with fov 0): diag(2/size, 2/size, 0.5/50). The fit replaces the
/// extents, but the scale still enters the top-line width test.
pub fn light_projection(map_size: u32) -> Mat4 {
    let s = 2.0 / map_size as f32;
    Mat4::from_diagonal(Vec4::new(s, s, 0.5 / LIGHT_EYE_DISTANCE, 1.0))
}

/// Light clip to texture (0x100463a0): u = 0.5x + 0.5, v = 0.5 − 0.5y, no half-texel offset.
pub fn texture_matrix(light_view_proj: Mat4) -> Mat4 {
    let t = Mat4::from_cols(Vec4::new(0.5, 0.0, 0.0, 0.0), Vec4::new(0.0, -0.5, 0.0, 0.0), Vec4::Z, Vec4::new(0.5, 0.5, 0.0, 1.0));
    t * light_view_proj
}

/// Caster texel-length probe (0x100436f0): light clip, + scale/65535 in z, back to world.
pub fn texel_length_matrix(light_view_proj: Mat4, scale: f32) -> Mat4 {
    let dz = Mat4::from_translation(Vec3::new(0.0, 0.0, scale * 1.5259022e-5));
    light_view_proj.inverse() * dz * light_view_proj
}

/// Biased caster position, as the CROSS caster vertex shader computes it (sm.hlsl). `normal` is the object normal
/// times the world 3×3, not renormalised (object +Z for NO_NORMAL meshes). `smooth` is the SMOOTH variant, used by
/// ground and opaque-biased casters (0x10044140).
pub fn caster_position(pos: Vec3, normal: Vec3, light_dir: Vec3, texel_tm: &Mat4, low_res: bool, smooth: bool) -> Vec3 {
    let probe = *texel_tm * pos.extend(1.0);
    let mut texel = pos.distance(probe.truncate() / probe.w);
    if low_res {
        texel *= 2.0;
    }
    let by_normal = (1.0 - normal.dot(-light_dir).clamp(0.0, 1.0)) * BIAS_BY_NORMAL;
    let mut p = if smooth { pos - normal * by_normal } else { pos + light_dir * by_normal };
    p += (texel * BIAS_BY_TEXEL_LENGTH).powf(TEXEL_LENGTH_POWER) * light_dir;
    p
}

/// Shadow fade by distance to the eye (receive.inc): added to the shadow term, which is then capped at 1.
/// `haze` is (start, end) for materials drawn with HAZE, None otherwise.
pub fn haze_falloff(distance: f32, haze: Option<(f32, f32)>) -> f32 {
    match haze {
        Some((start, end)) => 1.0 - ((end * HAZE_FADE - distance) * 2.0 / (end - start)).clamp(0.0, 1.0),
        None => 0.0,
    }
}

/// Camera near and far from a perspective_lh-style matrix.
fn near_far(proj: &Mat4) -> (f32, f32) {
    let q = proj.z_axis.z;
    let near = -proj.w_axis.z / q;
    (near, q * near / (q - 1.0))
}

fn with_near_far(proj: &Mat4, near: f32, far: f32) -> Mat4 {
    let mut p = *proj;
    p.z_axis.z = far / (far - near);
    p.w_axis.z = -near * far / (far - near);
    p
}

/// Transform with divide, |w| below 1e-5 pushed to ±1e-5 (0x10013340).
fn xform(m: &Mat4, p: Vec3) -> Vec3 {
    let v = *m * p.extend(1.0);
    let mut w = v.w;
    if w.abs() < 1e-5 {
        w = if w <= 0.0 { -1e-5 } else { 1e-5 };
    }
    v.truncate() / w
}

/// eCamera::UnXform (0x100203b0): world point on the ray through NDC `xy` at height `h`.
fn unxform(inv: &Mat4, xy: Vec2, h: f32) -> Vec3 {
    let (r2, r3) = (inv.row(2), inv.row(3));
    let mut den = h * r3.z - r2.z;
    if den.abs() <= 1e-5 {
        den = if den >= 0.0 { 1e-5 } else { -1e-5 };
    }
    let z = (r2.x * xy.x + r2.y * xy.y + r2.w - h * (r3.x * xy.x + r3.y * xy.y + r3.w)) / den;
    xform(inv, xy.extend(z))
}

/// Clip a frustum edge to heights zmin..zmax (0x10043a30). Points keep the edge order; a level edge
/// (|dz| ≤ 1e-4) gives only its higher end.
fn clip_to_slab(p: Vec3, q: Vec3, zmin: f32, zmax: f32) -> ([Vec3; 2], usize) {
    let swapped = p.z < q.z;
    let (hi, lo) = if swapped { (q, p) } else { (p, q) };
    if hi.z < zmin || zmax < lo.z {
        return ([Vec3::ZERO; 2], 0);
    }
    if (hi.z - lo.z).abs() <= 1e-4 {
        return ([hi, Vec3::ZERO], 1);
    }
    let top = if zmax > hi.z { hi.z } else { zmax };
    let bottom = if zmin < lo.z { lo.z } else { zmin };
    let at = |h: f32| hi + (lo - hi) * ((hi.z - h) / (hi.z - lo.z));
    let (a, b) = (at(top), at(bottom));
    (if swapped { [b, a] } else { [a, b] }, 2)
}

/// xGeometry::IntersectingLines (geometry.dll 0x1001e890): (t, s) with p + d·t = q + e·s, None when
/// |d × e| < 1e-5.
fn intersect(p: Vec2, d: Vec2, q: Vec2, e: Vec2) -> Option<(f32, f32)> {
    let cross = e.x * d.y - d.x * e.y;
    if cross.abs() < 1e-5 {
        return None;
    }
    let w = q - p;
    Some(((w.y * e.x - w.x * e.y) / cross, (w.y * d.x - w.x * d.y) / cross))
}

/// Unit 2D direction, `fallback` when the squared length is ≤ 1e-5 (the TSM's guard).
fn unit_or(v: Vec2, fallback: Vec2) -> Vec2 {
    let l2 = v.length_squared();
    if l2 <= EPS {
        fallback
    } else {
        v / l2.sqrt()
    }
}

/// Light depth range of the casting volumes (0x10043eb0).
fn volume_depth(light: &Mat4, boxes: &[(Vec3, Vec3)]) -> Option<(f32, f32)> {
    let (mut lo, mut hi) = (1e38f32, -1e38f32);
    for &(a, b) in boxes {
        for i in 0..8 {
            let c = Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z });
            let z = xform(light, c).z;
            lo = lo.min(z);
            hi = hi.max(z);
        }
    }
    // The original keeps (1e38, −1e38) for an empty list; fall back to the caller's range instead.
    (lo < hi).then_some((lo, hi))
}

/// Box fit (0x10044320): screen-corner rays at zmin and zmax, bounded in light space, mapped to x, y −1..1 and
/// z 0..1 (z range from the casting volumes for the ground type).
fn box_fit(kind: ShadowType, light: &Mat4, cam_inv: &Mat4, zmin: f32, zmax: f32, volumes: &[(Vec3, Vec3)]) -> Mat4 {
    const XY: [Vec2; 4] = [Vec2::new(1.0, 1.0), Vec2::new(1.0, -1.0), Vec2::new(-1.0, -1.0), Vec2::new(-1.0, 1.0)];
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for i in 0..8 {
        let p = xform(light, unxform(cam_inv, XY[i % 4], if i < 4 { zmin } else { zmax }));
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let mut size = hi - lo;
    let mut z0 = lo.z;
    if !kind.is_depth() {
        if let Some((a, b)) = volume_depth(light, volumes) {
            z0 = a;
            size.z = b - a;
        }
    }
    let size = size.max(Vec3::splat(EPS));
    let s = Vec3::new(2.0 / size.x, 2.0 / size.y, 1.0 / size.z);
    let t = Vec3::new(-(lo.x * s.x + 1.0), -(lo.y * s.y + 1.0), -(z0 * s.z));
    Mat4::from_translation(t) * Mat4::from_scale(s) * *light
}

/// Trapezoidal fit (0x100445f0). None where the original falls back to the box fit.
fn trapezoid_fit(settings: &ShadowSettings, light: &Mat4, cam_inv: &Mat4, zmin: f32, zmax: f32, scene: &ShadowScene) -> Option<Mat4> {
    const NDC: [Vec3; 8] = [
        Vec3::new(1.0, 1.0, 0.0),
        Vec3::new(1.0, -1.0, 0.0),
        Vec3::new(-1.0, -1.0, 0.0),
        Vec3::new(-1.0, 1.0, 0.0),
        Vec3::new(1.0, 1.0, 1.0),
        Vec3::new(1.0, -1.0, 1.0),
        Vec3::new(-1.0, -1.0, 1.0),
        Vec3::new(-1.0, 1.0, 1.0),
    ];
    const EDGES: [(usize, usize); 12] = [(0, 1), (1, 2), (2, 3), (3, 0), (0, 4), (1, 5), (2, 6), (3, 7), (4, 5), (5, 6), (6, 7), (7, 4)];
    let c = NDC.map(|p| xform(cam_inv, p));

    // Frustum ∩ slab vertices in light space: list 0 = near quad and the near end of the side edges, list 1 = rest.
    let mut lists: [Vec<Vec3>; 2] = [Vec::with_capacity(12), Vec::with_capacity(12)];
    let (mut zlo, mut zhi) = (f32::MAX, f32::MIN);
    for (e, &(a, b)) in EDGES.iter().enumerate() {
        let (pts, n) = clip_to_slab(c[a], c[b], zmin, zmax);
        for (j, p) in pts[..n].iter().enumerate() {
            let q = xform(light, *p);
            zlo = zlo.min(q.z);
            zhi = zhi.max(q.z);
            lists[if e < 4 || (e < 8 && j == 0) { 0 } else { 1 }].push(q);
        }
    }
    if lists[0].is_empty() || lists[1].is_empty() {
        return None;
    }
    let pts: Vec<Vec2> = lists.iter().flatten().map(|p| p.truncate()).collect();
    let (z0, z1) = if settings.kind.is_depth() { (zlo, zhi) } else { volume_depth(light, scene.casting_volumes).unwrap_or((zlo, zhi)) };
    let lz = Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 / (z1 - z0))) * Mat4::from_translation(Vec3::new(0.0, 0.0, -z0)) * *light;

    // Footprint on z = zmin: s0 top right, s1 bottom right, s2 bottom left, s3 top left. Top corners come from the
    // far edges when the far plane reaches above zmin.
    let at = |hi: Vec3, lo: Vec3| {
        let dz = hi.z - lo.z;
        if dz <= EPS {
            lo
        } else {
            lo + (hi - lo) * ((zmin - lo.z) / dz)
        }
    };
    let (s0, s3) = if zmin < c[4].z || zmin < c[7].z {
        (at(c[4], c[5]), at(c[7], c[6]))
    } else {
        (unxform(cam_inv, Vec2::new(1.0, 1.0), zmin), unxform(cam_inv, Vec2::new(-1.0, 1.0), zmin))
    };
    let s1 = unxform(cam_inv, Vec2::new(1.0, -1.0), zmin);
    let s2 = unxform(cam_inv, Vec2::new(-1.0, -1.0), zmin);
    let s = [s0, s1, s2, s3].map(|p| xform(&lz, p));
    let near_len = (s[1] - s[2]).length(); // 3D, light units (z included as the original does)
    let (s0, s1, s2, s3) = (s[0].truncate(), s[1].truncate(), s[2].truncate(), s[3].truncate());

    // Top (near) and base (far) lines along the near edge, pushed to the extreme points.
    let u = unit_or(s2 - s1, Vec2::X);
    let mid = (s1 + s2) * 0.5;
    let n = Vec2::new(u.y, -u.x);
    let (mut dmin, mut dmax) = (1e38f32, -1e38f32);
    for p in &pts {
        let d = (*p - mid).dot(n);
        dmin = dmin.min(d);
        dmax = dmax.max(d);
    }
    let base = mid + n * dmax;
    let top = if settings.move_top_line { mid + n * dmin } else { mid };

    // Side lines along the footprint's right and left edges, pushed outwards to the extreme points.
    let dr = unit_or(s1 - s0, Vec2::X);
    let dl = unit_or(s3 - s2, Vec2::X);
    let (nr, nl) = (Vec2::new(-dr.y, dr.x), Vec2::new(-dl.y, dl.x));
    let (mut pr, mut pl) = (pts[0], pts[0]);
    let (mut br, mut bl) = (-1e38f32, -1e38f32);
    for p in &pts {
        let d = (*p - s0).dot(nr);
        if br < d {
            br = d;
            pr = *p;
        }
        let d = (*p - s2).dot(nl);
        if bl < d {
            bl = d;
            pl = *p;
        }
    }

    // A right∩base, B right∩top, C left∩top, D left∩base.
    let a = pr + dr * intersect(pr, dr, base, u)?.0;
    let mut b = pr + dr * intersect(pr, dr, top, u)?.0;
    let mut cc = pl + dl * intersect(pl, dl, top, u)?.0;
    let d = pl + dl * intersect(pl, dl, base, u)?.0;
    if settings.scale_top_line {
        let bc = b - cc;
        let top_len = bc.length();
        let w = near_len.min((a - d).length() - EPS);
        if top_len < w {
            let dir = if top_len.abs() >= EPS { bc / top_len } else { Vec2::NEG_X };
            let m = (b + cc) * 0.5;
            b = m + dir * (w * 0.5);
            cc = m - dir * (w * 0.5);
        }
    }

    // Map the trapezoid to the unit square: top edge centred and level, apex at the origin, base midpoint on the
    // y axis, C to (−1, 1), then the projective step (x, y + 1, z, y) and y scaled to −1..1 (top to −1).
    let mut nm = Mat4::from_translation(Vec3::new(-(cc.x + b.x) * 0.5, -(b.y + cc.y) * 0.5, 0.0));
    nm = Mat4::from_rotation_z(-(b.y - cc.y).atan2(b.x - cc.x)) * nm;
    let apex = a + (b - a) * intersect(a, b - a, d, cc - d)?.0;
    nm = Mat4::from_translation(-xform(&nm, apex.extend(0.0))) * nm;
    let m = xform(&nm, ((a + d) * 0.5).extend(0.0));
    nm = Mat4::from_cols(Vec4::X, Vec4::new(-m.x / m.y, 1.0, 0.0, 0.0), Vec4::Z, Vec4::W) * nm;
    let cp = xform(&nm, cc.extend(0.0));
    nm = Mat4::from_scale(Vec3::new(-1.0 / cp.x, 1.0 / cp.y, 1.0)) * nm;
    nm = Mat4::from_cols(Vec4::X, Vec4::new(0.0, 1.0, 0.0, 1.0), Vec4::Z, Vec4::Y) * nm;
    let (mut ymin, mut ymax) = (1e38f32, -1e38f32);
    for q in [a, b, cc, d] {
        let y = xform(&nm, q.extend(0.0)).y;
        ymin = ymin.min(y);
        ymax = ymax.max(y);
    }
    nm = Mat4::from_translation(Vec3::new(0.0, -(ymin + ymax) * 0.5, 0.0)) * nm;
    nm = Mat4::from_scale(Vec3::new(1.0, -2.0 / (ymax - ymin), 1.0)) * nm;
    Some(nm * lz)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game camera (see camera.rs): orbit `dist` around `target`, 65° horizontal fov at 4:3, near and far
    /// from the height range 0..25.6, far cut to the haze end.
    fn camera(target: Vec3, yaw: f32, pitch: f32, dist: f32, haze_end: f32) -> ShadowView {
        let back = Vec3::new(yaw.sin() * pitch.cos(), yaw.cos() * pitch.cos(), pitch.sin());
        let eye = target + back * dist;
        let hf = 1.134464f32 * 0.5;
        let c = std::f32::consts::FRAC_PI_2 - pitch;
        let mut near = (eye.z - 25.6) / (c - hf).cos() * hf.cos();
        let mut far = eye.z / (c + hf).cos() * hf.cos();
        let floor = if dist < 25.0 { 0.4 } else { 5.0 };
        if near < floor {
            near = floor;
        }
        if far <= 0.0 || near >= far || far > dist + 5000.0 {
            far = dist + 5000.0;
        }
        far = far.min(haze_end);
        let (t, q) = (hf.tan(), far / (far - near));
        let proj = Mat4::from_cols(
            Vec4::new(1.0 / t, 0.0, 0.0, 0.0),
            Vec4::new(0.0, 4.0 / 3.0 / t, 0.0, 0.0),
            Vec4::new(0.0, 0.0, q, 1.0),
            Vec4::new(0.0, 0.0, -q * near, 0.0),
        );
        ShadowView { view: Mat4::look_at_lh(eye, target, Vec3::Z), proj, eye, target, min_height: 0.0, max_height: 25.6 }
    }

    /// Light travelling at `elevation` below the horizon, turned `turn` from the camera's forward direction
    /// (0 = sun behind the camera, π/2 = from the side).
    fn sun(yaw: f32, turn: f32, elevation: f32) -> Vec3 {
        let a = yaw + turn;
        Vec3::new(-a.sin() * elevation.cos(), -a.cos() * elevation.cos(), -elevation.sin())
    }

    fn scene(sun_dir: Vec3, haze_end: f32) -> ShadowScene<'static> {
        ShadowScene { sun_dir, haze_end: Some(haze_end), scene_top: f32::MIN, casting_volumes: &[] }
    }

    /// Frustum points inside the frame's slab, sampled on an NDC grid.
    fn slab_points(view: &ShadowView, frame: &ShadowFrame) -> Vec<Vec3> {
        let (near, _) = near_far(&view.proj);
        let inv = (with_near_far(&view.proj, near, frame.far) * view.view).inverse();
        let mut out = Vec::new();
        for i in 0..=8 {
            for j in 0..=8 {
                for k in 0..=16 {
                    let ndc = Vec3::new(i as f32 / 4.0 - 1.0, j as f32 / 4.0 - 1.0, 1.0 - (k as f32 / 16.0).powi(3));
                    let p = xform(&inv, ndc);
                    if p.z >= frame.zmin && p.z <= frame.zmax {
                        out.push(p);
                    }
                }
            }
        }
        out
    }

    fn assert_inside(frame: &ShadowFrame, pts: &[Vec3], what: &str) {
        assert!(!pts.is_empty(), "{what}: no points");
        for p in pts {
            let v = frame.light_view_proj * p.extend(1.0);
            assert!(v.w > 0.0, "{what}: w {} at {p}", v.w);
            let q = v.truncate() / v.w;
            let tol = 2e-3;
            assert!(q.x.abs() <= 1.0 + tol && q.y.abs() <= 1.0 + tol, "{what}: {p} -> {q}");
            assert!(q.z >= -tol && q.z <= 1.0 + tol, "{what}: depth {p} -> {q}");
        }
    }

    const PRESET_SUNS: [Vec3; 6] = [
        Vec3::new(-0.852, -0.375, -0.366),
        Vec3::new(0.406, -0.352, -0.843),
        Vec3::new(0.094, -0.234, -0.968),
        Vec3::new(0.781, -0.328, -0.531),
        Vec3::new(-0.688, 0.383, -0.617),
        Vec3::new(0.023, -0.336, -0.942),
    ];

    #[test]
    fn presets() {
        let s = ShadowSettings::default();
        assert_eq!((s.kind, s.map_size), (ShadowType::CrossFilter, 2048));
        assert_eq!(ShadowQuality::Low.preset(), (ShadowType::Ground, 1024));
        assert_eq!(ShadowQuality::Medium.preset(), (ShadowType::Ground, 2048));
        assert_eq!(ShadowQuality::Highest.preset(), (ShadowType::CrossFilter, 4096));
        assert_eq!(ShadowQuality::Off.preset().0, ShadowType::None);
        assert!(s.kind.is_depth() && s.kind.filtered() && !s.low_resolution());
        assert_eq!(ShadowType::from_index(2), ShadowType::Cross);
        assert_eq!(s.buffer_size(), Vec4::new(2048.0, 1.0 / 2048.0, 0.0, 0.0));
        assert_eq!(s.caster_radius(Some(200.0)), Some(150.0));
    }

    #[test]
    fn caster_and_receiver_rules() {
        assert!(casts(true, true, 0x33) && !casts(true, true, 0x32) && !casts(false, true, 0xff));
        assert!(receives(ShadowType::CrossFilter, false, true, 0xff));
        assert!(!receives(ShadowType::Ground, false, true, 0xff) && receives(ShadowType::Ground, true, true, 0xff));
        assert!(!receives(ShadowType::None, true, true, 0xff) && !receives(ShadowType::Cross, true, false, 0xff));
        assert!(caster_opaque(true, true, false) && caster_opaque(false, false, false) && !caster_opaque(false, true, false));
        assert!(CASTER_LAYERS.contains(&"ground") && !CASTER_LAYERS.contains(&"grounddecal"));
    }

    #[test]
    fn light_view_is_look_at() {
        let target = Vec3::new(120.0, -40.0, 3.0);
        let dir = light_direction(Vec3::new(0.3, -0.5, -0.8));
        let want = Mat4::look_at_lh(target - dir * 50.0, target, Vec3::Z);
        assert!(light_view(target, dir).abs_diff_eq(want, 1e-4));
        let v = light_view(target, Vec3::NEG_Z);
        assert!(v.is_finite());
        let p = v * target.extend(1.0);
        assert!((p.truncate() - Vec3::new(0.0, 0.0, 50.0)).length() < 1e-3);
        assert!((v * (target + Vec3::X).extend(1.0)).x > p.x);
        assert_eq!(light_direction(Vec3::ZERO), Vec3::Z);
        assert!((light_direction(Vec3::new(0.0, 3.0, -4.0)) - Vec3::new(0.0, 0.6, -0.8)).length() < 1e-6);
    }

    #[test]
    fn edge_clip() {
        let (p, n) = clip_to_slab(Vec3::new(0.0, 0.0, 10.0), Vec3::new(10.0, 0.0, -10.0), 0.0, 5.0);
        assert_eq!(n, 2);
        assert!((p[0] - Vec3::new(2.5, 0.0, 5.0)).length() < 1e-5 && (p[1] - Vec3::new(5.0, 0.0, 0.0)).length() < 1e-5);
        let (q, n) = clip_to_slab(Vec3::new(10.0, 0.0, -10.0), Vec3::new(0.0, 0.0, 10.0), 0.0, 5.0);
        assert_eq!(n, 2);
        assert!((q[0] - p[1]).length() < 1e-5 && (q[1] - p[0]).length() < 1e-5);
        assert_eq!(clip_to_slab(Vec3::new(0.0, 0.0, 1.0), Vec3::new(9.0, 0.0, 1.0), 0.0, 5.0), ([Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO], 1));
        assert_eq!(clip_to_slab(Vec3::new(0.0, 0.0, 7.0), Vec3::new(9.0, 0.0, 6.0), 0.0, 5.0).1, 0);
    }

    #[test]
    fn unxform_hits_height() {
        let v = camera(Vec3::new(10.0, 20.0, 0.0), 0.4, 0.76, 43.6, 200.0);
        let vp = v.proj * v.view;
        let w = unxform(&vp.inverse(), Vec2::new(0.3, -0.5), 2.0);
        assert!((w.z - 2.0).abs() < 1e-3);
        let back = xform(&vp, w);
        assert!((back.truncate() - Vec2::new(0.3, -0.5)).length() < 1e-4);
    }

    #[test]
    fn covers_view_over_game_cameras() {
        let s = ShadowSettings::default();
        let (mut used, mut total) = (0, 0);
        for sun_dir in PRESET_SUNS {
            for yi in 0..12 {
                let yaw = yi as f32 * std::f32::consts::FRAC_PI_6;
                for pitch in [0.6f32, 0.76, 1.0] {
                    for dist in [18.0f32, 43.6, 50.0] {
                        let v = camera(Vec3::new(100.0, 100.0, 3.0), yaw, pitch, dist, 200.0);
                        let f = fit(&s, &v, &scene(sun_dir, 200.0));
                        used += f.trapezoid as usize;
                        total += 1;
                        assert_inside(&f, &slab_points(&v, &f), &format!("sun {sun_dir} yaw {yaw} pitch {pitch} dist {dist}"));
                    }
                }
            }
        }
        // Both fits occur; see trapezoid_needs_light_along_view.
        assert!(used > total / 10 && used < total, "trapezoid {used}/{total}");
    }

    #[test]
    fn trapezoid_needs_light_along_view() {
        // The near-edge length that caps the top edge includes normalised light depth, so a light across the
        // view widens the top to the base, the sides go parallel and the box fit is used.
        let s = ShadowSettings::default();
        for yaw in [0.0f32, 1.3, 2.8, 4.0] {
            let v = camera(Vec3::new(50.0, -20.0, 1.0), yaw, 0.76, 43.6, 200.0);
            for (turn, want) in
                [(0.0f32, true), (std::f32::consts::PI, true), (std::f32::consts::FRAC_PI_2, false), (-std::f32::consts::FRAC_PI_2, false)]
            {
                let f = fit(&s, &v, &scene(sun(yaw, turn, 0.8), 200.0));
                assert_eq!(f.trapezoid, want, "yaw {yaw} turn {turn}");
            }
        }
    }

    #[test]
    fn trapezoid_gives_near_side_more_texels() {
        let yaw = 0.5;
        let v = camera(Vec3::ZERO, yaw, 0.76, 43.6, 200.0);
        let f = fit(&ShadowSettings::default(), &v, &scene(sun(yaw, 0.0, 0.8), 200.0));
        assert!(f.trapezoid);
        let inv = (v.proj * v.view).inverse();
        let near_mid = unxform(&inv, Vec2::new(0.0, -1.0), f.zmin);
        let far_mid = unxform(&inv, Vec2::new(0.0, 0.9), f.zmin);
        let y = |p: Vec3| xform(&f.light_view_proj, p).y;
        assert!(y(near_mid) < -0.8 && y(far_mid) > y(near_mid));
        let right = v.view.row(0).truncate();
        let span = |p: Vec3| (xform(&f.light_view_proj, p + right) - xform(&f.light_view_proj, p)).truncate().length();
        assert!(span(near_mid) > 1.5 * span(far_mid));
    }

    #[test]
    fn winding_kept() {
        let tri = [Vec3::new(0.0, 0.0, 1.0), Vec3::new(10.0, 0.0, 1.0), Vec3::new(0.0, 10.0, 1.0)];
        let area = |m: &Mat4| {
            let [a, b, c] = tri.map(|p| xform(m, p).truncate());
            (b - a).perp_dot(c - a)
        };
        let mut fits = Vec::new();
        for (yaw, turn) in [(2.2f32, 0.0f32), (2.2, 1.4), (0.3, 3.0)] {
            let v = camera(Vec3::ZERO, yaw, 0.7, 43.6, 200.0);
            let f = fit(&ShadowSettings::default(), &v, &scene(sun(yaw, turn, 1.0), 200.0));
            let light = light_projection(2048) * light_view(v.target, f.light_dir);
            assert_eq!(area(&light).signum(), area(&f.light_view_proj).signum(), "yaw {yaw} turn {turn} tsm {}", f.trapezoid);
            fits.push(f.trapezoid);
        }
        assert!(fits.contains(&true) && fits.contains(&false));
    }

    #[test]
    fn box_fit_outside_pitch_band() {
        let s = ShadowSettings::default();
        for pitch in [1.56f32, 0.02] {
            let v = camera(Vec3::new(0.0, 0.0, 1.0), 0.3, pitch, 43.6, 200.0);
            let f = fit(&s, &v, &scene(sun(0.3, 0.0, 0.9), 200.0));
            assert!(!f.trapezoid);
            if pitch > 1.0 {
                assert_inside(&f, &slab_points(&v, &f), "steep");
            }
        }
    }

    #[test]
    fn ground_type_depth_from_volumes() {
        let s = ShadowSettings::for_quality(ShadowQuality::Medium);
        let boxes = [(Vec3::new(-300.0, -300.0, -1.0), Vec3::new(300.0, 300.0, 40.0))];
        for turn in [0.0f32, 1.5] {
            let v = camera(Vec3::ZERO, 0.4, 0.76, 43.6, 200.0);
            let f = fit(&s, &v, &ShadowScene { casting_volumes: &boxes, ..scene(sun(0.4, turn, 0.9), 200.0) });
            assert_inside(&f, &slab_points(&v, &f), &format!("ground turn {turn}"));
        }
    }

    #[test]
    fn far_clamped_by_haze() {
        let s = ShadowSettings::default();
        let v = camera(Vec3::ZERO, 0.0, 0.6, 43.6, 200.0);
        assert!((near_far(&v.proj).1 - 200.0).abs() < 0.1);
        let f = fit(&s, &v, &scene(sun(0.0, 0.0, 0.9), 200.0));
        assert!((f.far - 150.0).abs() < 1e-3);
        assert_inside(&f, &slab_points(&v, &f), "hazy");
        let open = fit(&s, &v, &ShadowScene { haze_end: None, ..scene(sun(0.0, 0.0, 0.9), 200.0) });
        assert!((open.far - 200.0).abs() < 0.1);
    }

    #[test]
    fn slab_heights() {
        let s = ShadowSettings::default();
        let v = camera(Vec3::ZERO, 0.0, 1.0, 50.0, 200.0);
        let up = ShadowScene { scene_top: 30.0, ..scene(sun(0.0, 0.0, 0.9), 200.0) };
        assert!((fit(&s, &v, &up).zmax - 30.0).abs() < 1e-4);
        let ground = ShadowSettings { kind: ShadowType::Ground, ..s };
        assert!((fit(&ground, &v, &up).zmax - 25.6).abs() < 1e-4);
        // A low camera: the slab top comes down to the top of the near plane.
        let low = camera(Vec3::ZERO, 0.0, 0.6, 18.0, 200.0);
        let f = fit(&s, &low, &scene(sun(0.0, 0.0, 0.9), 200.0));
        let near_tl = xform(&(low.proj * low.view).inverse(), Vec3::new(-1.0, 1.0, 0.0));
        assert!(f.zmax < 25.6 && (f.zmax - near_tl.z).abs() < 1e-3 && f.zmin == 0.0);
    }

    #[test]
    fn texture_and_texel_matrices() {
        let t = texture_matrix(Mat4::IDENTITY);
        let uv = |x: f32, y: f32| {
            let v = t * Vec4::new(x, y, 0.3, 1.0);
            Vec2::new(v.x, v.y) / v.w
        };
        assert_eq!(uv(-1.0, 1.0), Vec2::ZERO);
        assert_eq!(uv(1.0, -1.0), Vec2::ONE);
        let v = camera(Vec3::ZERO, 1.0, 0.76, 43.6, 200.0);
        for turn in [0.0f32, 1.5] {
            let f = fit(&ShadowSettings::default(), &v, &scene(sun(1.0, turn, 0.9), 200.0));
            let p = Vec3::new(5.0, 7.0, 1.0);
            let moved = xform(&f.texel_length_tm, p);
            let (a, b) = (xform(&f.light_view_proj, p), xform(&f.light_view_proj, moved));
            assert!((b.z - a.z - 100.0 / 65535.0).abs() < 2e-5 && (b.truncate() - a.truncate()).length() < 1e-4);
            let r = f.texture_matrix * p.extend(1.0);
            assert!((Vec2::new(r.x, r.y) / r.w - Vec2::new(a.x * 0.5 + 0.5, 0.5 - a.y * 0.5)).length() < 1e-5);
        }
    }

    #[test]
    fn caster_bias() {
        let dir = light_direction(Vec3::new(0.2, 0.1, -1.0));
        let tm = Mat4::from_translation(dir * 0.01);
        let p = Vec3::new(1.0, 2.0, 3.0);
        let texel = (0.01f32 * BIAS_BY_TEXEL_LENGTH).powf(TEXEL_LENGTH_POWER);
        let facing = caster_position(p, -dir, dir, &tm, false, false);
        assert!((facing - (p + dir * texel)).length() < 1e-6);
        let side = Vec3::X.cross(dir).normalize();
        let grazing = caster_position(p, side, dir, &tm, false, false);
        assert!((grazing - (p + dir * (0.5 + texel))).length() < 1e-5);
        let smooth = caster_position(p, side, dir, &tm, false, true);
        assert!((smooth - (p - side * 0.5 + dir * texel)).length() < 1e-5);
        let low = caster_position(p, -dir, dir, &tm, true, false);
        assert!((low - (p + dir * (0.02f32 * BIAS_BY_TEXEL_LENGTH).powf(TEXEL_LENGTH_POWER))).length() < 1e-6);
    }

    #[test]
    fn haze_fade() {
        let haze = Some((50.0, 200.0));
        assert_eq!(haze_falloff(20.0, haze), 0.0);
        assert_eq!(haze_falloff(75.0, haze), 0.0);
        assert!((haze_falloff(112.5, haze) - 0.5).abs() < 1e-5);
        assert_eq!(haze_falloff(150.0, haze), 1.0);
        assert_eq!(haze_falloff(9000.0, None), 0.0);
    }
}
