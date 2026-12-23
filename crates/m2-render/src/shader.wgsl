// m2-render world shader: one shader for every material kind, ported from
// the original's HLSL (simple_vs, simple_ps, twotex_ps, envmap_ps,
// bump_specular/*, sky.hlsl, tools.inc, fogofwar.inc) with the defines as
// per-draw flags. Geometry is in world space (identity world matrix).

struct Frame {
    view_proj: mat4x4<f32>,
    // Main camera (water REAL_REFLECTION projects with it, PS c6..c9).
    main_view_proj: mat4x4<f32>,
    sky_world: mat4x4<f32>,
    // xyz camera origin (VS c6), w time in seconds.
    eye: vec4<f32>,
    // Direction the sun light travels.
    sun_dir: vec4<f32>,
    // rgb diffuse, w intensity (diffuse_intensity, PS c14).
    sun_diffuse: vec4<f32>,
    // Ambient * intensity (PS c1).
    ambient: vec4<f32>,
    specular: vec4<f32>,
    // x 1/(end-start), y end, z boundary width (VS c4), w 1 when haze is on.
    haze: vec4<f32>,
    haze_color: vec4<f32>,
    // Boundary rect minx, miny, maxx, maxy (VS c5).
    haze_bound: vec4<f32>,
    // x fogAmount, y fogBrightness (PS c12), z 1 when the fog map is bound.
    fog: vec4<f32>,
    // uv = (xy - fog_xform.xy) * fog_xform.zw (WorldToFogmap).
    fog_xform: vec4<f32>,
    // xy wind direction * amplitude * 0.05, z phase in radians (VS c16, global).
    wind: vec4<f32>,
    // x > 0.5: drop fragments below z = y (water reflection clip plane);
    // z scales the layer depth bias (0 in the reflection pass), w 1 in the
    // glow pass.
    clip: vec4<f32>,
    // x cos, y sin of the sun azimuth (sky env matrix rows), z water height.
    sky: vec4<f32>,
    // Sun shadow map (shadow/sm.hlsl, shadow/receive.inc): world to light
    // clip (caster VS c9), world to (u w, v w, z, w) (receiver VS c88), the
    // texel-length probe (caster VS c88).
    light_vp: mat4x4<f32>,
    shadow_tm: mat4x4<f32>,
    texel_tm: mat4x4<f32>,
    // xyz direction the sun light travels (caster VS c3), w texel length
    // scale (2 with LOW_RESOLUTION).
    light: vec4<f32>,
    // x 1 when the shadow map is drawn, y 0.75 haze end, z 2 / (end - start),
    // w 1 when the haze falloff applies.
    shadow: vec4<f32>,
    // x the number of local lights.
    local_n: vec4<f32>,
    locals: array<LocalLight, 8>,
};

// eLightDesc of a local light (PS c14..29 per light): diffuse rgb and
// intensity, position, attenuations (-1/(r-r0), r/(r-r0), 1/(cos(a0/2) -
// cos(a/2)), -cos(a/2) * z) and the spot direction (w 1 for a spot).
struct LocalLight {
    diffuse_intensity: vec4<f32>,
    position: vec4<f32>,
    attenuations: vec4<f32>,
    dir: vec4<f32>,
};

struct Draw {
    // x kind, y flags, z alpha reference 0..255.
    mode: vec4<u32>,
    luminosity: vec4<f32>,
    tfactor: vec4<f32>,
    // Water colour (PS c5) / bump specular colour (PS c31).
    color: vec4<f32>,
    // Envmap amount / bumpiness / water reflection min, max, power (PS c3).
    params: vec4<f32>,
    // Texture transform rows (VS c7, c8).
    uv_x: vec4<f32>,
    uv_y: vec4<f32>,
    // x NDC depth bias, y water bump phase, z entity opacity.
    misc: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var fogmap: texture_2d<f32>;
@group(0) @binding(2) var reflection: texture_2d<f32>;
@group(0) @binding(3) var sky_cube: texture_cube<f32>;
@group(0) @binding(4) var s_clamp: sampler;
@group(0) @binding(5) var shadow_map: texture_depth_2d;
@group(0) @binding(6) var shadow_cmp: sampler_comparison;
// Caster pass only: the alpha test's point sampler.
@group(0) @binding(7) var s_point: sampler;

@group(1) @binding(0) var t0: texture_2d<f32>;
@group(1) @binding(1) var t1: texture_2d<f32>;
@group(1) @binding(2) var t2: texture_2d<f32>;
@group(1) @binding(3) var env_cube: texture_cube<f32>;
@group(1) @binding(4) var volume: texture_3d<f32>;
@group(1) @binding(5) var s0: sampler;
@group(1) @binding(6) var s1: sampler;

@group(2) @binding(0) var<uniform> d: Draw;

const K_SIMPLE: u32 = 0u;
const K_TWOTEX: u32 = 1u;
const K_ENVMAP: u32 = 2u;
const K_BUMP: u32 = 3u;
const K_WATER: u32 = 4u;

const F_LIT: u32 = 1u;
const F_VCOLOR: u32 = 2u;
const F_TFACTOR: u32 = 4u;
const F_TWO_TEX: u32 = 8u;
const F_TEXMUL: u32 = 16u;
const F_MOD2X: u32 = 32u;
const F_HAZE: u32 = 64u;
const F_BOUNDARY: u32 = 128u;
const F_FOGMAP: u32 = 256u;
const F_UV_POS: u32 = 512u;
const F_WIND: u32 = 1024u;
const F_MASK: u32 = 2048u;
const F_BUMP: u32 = 4096u;
const F_SPEC: u32 = 8192u;
const F_REAL_REFL: u32 = 16384u;
const F_TEST: u32 = 32768u;
const F_TEST_EQUAL: u32 = 65536u;
const F_HAZE_BLACK: u32 = 131072u;
const F_UV1: u32 = 262144u;
const F_TEXMORPH: u32 = 1048576u;
const F_SPRITE: u32 = 2097152u;
const F_CAST: u32 = 4194304u;
const F_RECEIVE: u32 = 8388608u;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv1: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(5) tangent: vec4<f32>,
};

struct VOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) refl: vec3<f32>,
    @location(5) haze: f32,
    @location(6) tangent: vec3<f32>,
    @location(7) binormal: vec3<f32>,
    // Shadow map coordinate (u w, v w, z, w) and the haze falloff.
    @location(8) sm: vec4<f32>,
    @location(9) falloff: f32,
};

fn has(f: u32) -> bool {
    return (d.mode.y & f) != 0u;
}

@vertex
fn vs_main(v: VIn) -> VOut {
    var p = v.pos;
    if has(F_WIND) {
        // tools.inc ApplyWind with WIND_GLOBAL: scale and phase per vertex.
        let a = sin(frame.wind.z + v.uv1.y) * v.uv1.x;
        p = vec3<f32>(p.xy + frame.wind.xy * a, p.z);
    }
    var o: VOut;
    var clip = frame.view_proj * vec4<f32>(p, 1.0);
    // Layer depth bias: the projection post-multiplied by a z translation.
    clip.z = clip.z + d.misc.x * frame.clip.z * clip.w;
    o.clip = clip;
    o.world = p;
    let n = normalize(v.normal);
    o.normal = n;
    let to_cam = frame.eye.xyz - p;
    let dist = length(to_cam);
    var h = 1.0;
    if has(F_HAZE) {
        // HAZE_CALC and BOUNDARY_APPLY.
        h = clamp((frame.haze.y - dist) * frame.haze.x, 0.0, 1.0);
        if has(F_BOUNDARY) {
            let b = frame.haze_bound;
            let w = frame.haze.z;
            let k1 = max(min(p.x - b.x, b.z - p.x), 0.0);
            let k2 = max(min(p.y - b.y, b.w - p.y), 0.0);
            if k1 < w {
                h = h * k1 / w;
            }
            if k2 < w {
                h = h * k2 / w;
            }
        }
    }
    o.haze = h;
    // receive.inc: smCoord = texture matrix * posW; _FalloffByHaze fades the
    // shadow out from 0.5 to 0.75 of the haze end (with haze on).
    o.sm = frame.shadow_tm * vec4<f32>(p, 1.0);
    var fo = 0.0;
    if has(F_HAZE) && frame.shadow.w > 0.5 {
        fo = 1.0 - clamp((frame.shadow.y - dist) * frame.shadow.z, 0.0, 1.0);
    }
    o.falloff = fo;
    var uv0: vec2<f32>;
    if has(F_UV_POS) {
        uv0 = vec2<f32>(dot(vec4<f32>(p, 1.0), d.uv_x), dot(vec4<f32>(p, 1.0), d.uv_y));
    } else {
        uv0 = vec2<f32>(dot(vec3<f32>(v.uv, 1.0), d.uv_x.xyz), dot(vec3<f32>(v.uv, 1.0), d.uv_y.xyz));
    }
    var uv1 = uv0;
    if has(F_UV1) {
        uv1 = v.uv1;
    }
    o.uv = vec4<f32>(uv0, uv1);
    o.color = v.color;
    // REFLECTION_CUBE: reflect(positionToCamera, normal).xzy with xy negated.
    let r = reflect(to_cam, n);
    o.refl = vec3<f32>(-r.x, -r.z, r.y);
    o.tangent = v.tangent.xyz;
    o.binormal = cross(v.tangent.xyz, n) * v.tangent.w;
    return o;
}

// GetLightAttenuationParallel for the sun.
fn sun_k(n: vec3<f32>) -> f32 {
    return max(dot(n, -frame.sun_dir.xyz), 0.0) * frame.sun_diffuse.w;
}

// tools.inc GetLightAttenuationPoint / Spot for the local lights, summed
// (their additive passes in the original; no shadow).
fn local_lights(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    let count = u32(frame.local_n.x);
    for (var i = 0u; i < 8u; i = i + 1u) {
        if i >= count {
            break;
        }
        let l = frame.locals[i];
        var to_l = l.position.xyz - p;
        let dist = length(to_l);
        to_l = to_l / max(dist, 1e-6);
        var k = max(dot(n, to_l), 0.0);
        k = k * clamp(dist * l.attenuations.x + l.attenuations.y, 0.0, 1.0);
        if l.dir.w > 0.5 {
            let cos_l = dot(-l.dir.xyz, to_l);
            k = k * clamp(cos_l * l.attenuations.z + l.attenuations.w, 0.0, 1.0);
        }
        sum = sum + l.diffuse_intensity.rgb * (k * l.diffuse_intensity.w);
    }
    return sum;
}

// The light sum of simple_ps/twotex_ps: sun times its shadow + ambient,
// or 1 unlit.
fn lighting(n: vec3<f32>, sh: f32, p: vec3<f32>) -> vec3<f32> {
    // The glow pass zeroes the sun's intensity (render.dll 0x1004c4f0).
    if has(F_LIT) && frame.clip.w > 0.5 {
        return frame.ambient.rgb;
    }
    if has(F_LIT) {
        return frame.sun_diffuse.rgb * sun_k(n) * sh + frame.ambient.rgb + local_lights(p, n);
    }
    return vec3<f32>(1.0);
}

// receive.inc: 1 lit, 0 in the sun shadow. The receiver's light depth is
// compared LessEqual against the map with a bilinear 2x2 PCF (the D24X8
// hardware compare; R32F FILTER blends the same taps), then the haze
// falloff lifts it: min(term + falloff, 1).
fn shadow_term(sm: vec4<f32>, falloff: f32) -> f32 {
    if !has(F_RECEIVE) || frame.shadow.x < 0.5 || sm.w <= 0.0 {
        return 1.0;
    }
    let z = clamp(sm.z / sm.w, 0.0, 1.0);
    let t = textureSampleCompareLevel(shadow_map, shadow_cmp, sm.xy / sm.w, z);
    return min(t + falloff, 1.0);
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2125, 0.7154, 0.0721));
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    let kind = d.mode.x;
    let uv0 = i.uv.xy;
    let uv1 = i.uv.zw;
    let lum = d.luminosity.rgb;
    let tex0 = textureSample(t0, s0, uv0);
    let tex1 = textureSample(t1, s1, uv1);
    let tex2 = textureSample(t2, s0, uv0);
    let cube = textureSample(env_cube, s_clamp, i.refl);
    let sh = shadow_term(i.sm, i.falloff);
    var c: vec4<f32>;
    if kind == K_TWOTEX {
        let base = vec4<f32>(lighting(i.normal, sh, i.world) + lum, 1.0);
        if has(F_TEXMUL) {
            var m = tex0 * tex1;
            if has(F_MOD2X) {
                m = vec4<f32>(m.rgb * 2.0, m.a);
            }
            c = base * m;
        } else if has(F_TEXMORPH) {
            c = base * mix(tex1, tex0, d.params.x);
        } else {
            var tt = tex0.rgb;
            if has(F_TWO_TEX) {
                tt = mix(tex1.rgb, tex0.rgb, i.color.a);
            }
            c = vec4<f32>(base.rgb * tt * 2.0, tex0.a);
        }
        if has(F_TFACTOR) {
            c = c * d.tfactor;
        }
        if has(F_VCOLOR) {
            c = c * i.color;
        }
    } else if kind == K_ENVMAP {
        c = vec4<f32>(lighting(i.normal, sh, i.world) + lum, 1.0) * tex0;
        var amount = vec3<f32>(d.params.x);
        if has(F_MASK) {
            amount = tex2.rgb;
        }
        c = vec4<f32>(c.rgb + cube.rgb * amount, c.a);
        if has(F_VCOLOR) {
            c = c * i.color;
        }
        if has(F_TFACTOR) {
            c = c * d.tfactor;
        }
    } else if kind == K_BUMP {
        var n = normalize(i.normal);
        if has(F_BUMP) {
            let t = normalize(i.tangent);
            let b = normalize(i.binormal);
            let nm = normalize(tex1.agb * 2.0 - 1.0) * d.params.x;
            n = normalize(n + nm.x * t + nm.y * b);
        }
        var l = vec3<f32>(0.0);
        if has(F_LIT) {
            l = frame.sun_diffuse.rgb * sun_k(n);
            if has(F_SPEC) {
                let to_cam = normalize(frame.eye.xyz - i.world);
                let hv = normalize(-frame.sun_dir.xyz + to_cam);
                let sk = pow(max(dot(n, hv), 0.0), d.color.a);
                l = l + sk * d.color.rgb * tex2.rgb;
            }
            // Bump: the shadow scales the summed diffuse and specular.
            l = l * sh + frame.ambient.rgb + local_lights(i.world, n);
        } else {
            l = vec3<f32>(1.0);
        }
        c = vec4<f32>((l + lum) * tex0.rgb, tex0.a);
        if has(F_SPRITE) {
            c.a = i.color.a * tex0.a;
        }
        if has(F_VCOLOR) {
            c = vec4<f32>(c.rgb * i.color.rgb, c.a);
        }
        c = c * d.tfactor;
    } else if kind == K_WATER {
        var n = normalize(i.normal);
        var mtl = tex0;
        // Sampled unconditionally to keep texture reads in uniform control flow.
        let vol = textureSample(volume, s1, vec3<f32>(uv0, d.misc.y));
        if has(F_BUMP) {
            mtl = d.color;
            let t = normalize(i.tangent);
            let b = normalize(i.binormal);
            let nm = normalize(vol.rgb * 2.0 - 1.0);
            n = normalize(n + nm.x * t + nm.y * b);
        }
        let to_cam = normalize(frame.eye.xyz - i.world);
        var l = frame.sun_diffuse.rgb * sun_k(n);
        if has(F_SPEC) {
            let hv = normalize(-frame.sun_dir.xyz + to_cam);
            l = l + pow(max(dot(n, hv), 0.0), d.params.w) * frame.specular.rgb * frame.sun_diffuse.rgb;
        }
        l = l * sh + frame.ambient.rgb + lum;
        c = vec4<f32>(l * mtl.rgb, mtl.a);
        let fres = mix(d.params.x, d.params.y, pow(1.0 - abs(dot(to_cam, n)), d.params.z));
        var refl = cube.rgb;
        // REAL_REFLECTION: the reflection target at the main camera's projection
        // of the surface point pushed along the bumped normal.
        let q = frame.main_view_proj * vec4<f32>(i.world + vec3<f32>(n.xy * 4.0, 0.0), 1.0);
        let ruv = q.xy / q.w * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
        let real = textureSample(reflection, s_clamp, ruv).rgb;
        if has(F_REAL_REFL) {
            refl = real;
        } else {
            let r = reflect(to_cam, n);
            refl = textureSample(env_cube, s_clamp, vec3<f32>(-r.x, -r.z, r.y)).rgb;
        }
        c = vec4<f32>(c.rgb + fres * refl, c.a);
        if has(F_VCOLOR) {
            c = c * i.color;
        }
        c = c * d.tfactor;
    } else {
        // simple_ps
        c = vec4<f32>(lighting(i.normal, sh, i.world) + lum, 1.0) * tex0;
        if has(F_TFACTOR) {
            c = c * d.tfactor;
        }
        if has(F_VCOLOR) {
            c = c * i.color;
        }
    }
    // FOGMAP_APPLY
    let fuv = (i.world.xy - frame.fog_xform.xy) * frame.fog_xform.zw;
    let fog_k = textureSample(fogmap, s_clamp, fuv).r;
    if has(F_FOGMAP) && frame.fog.z > 0.5 {
        let lum_k = 1.0 - min(fog_k + frame.fog.x, 1.0);
        c = vec4<f32>(mix(c.rgb, vec3<f32>(luminance(c.rgb)), lum_k) * mix(frame.fog.y, 1.0, fog_k), c.a);
    }
    // HAZE_APPLY (black for ADD/MOD2X materials and additive passes); the
    // glow pass draws without haze.
    if has(F_HAZE) && frame.clip.w < 0.5 {
        var hc = frame.haze_color.rgb;
        if has(F_HAZE_BLACK) {
            hc = vec3<f32>(0.0);
        }
        c = vec4<f32>(mix(hc, c.rgb, i.haze), c.a);
    }
    // The entity's opacity scales the alpha of its colour (eScene::Paint).
    c = vec4<f32>(c.rgb, c.a * d.misc.z);
    // D3D alpha test on the 8-bit alpha (SetupBlend render.dll 0x10019e10).
    if has(F_TEST) {
        let a8 = u32(round(clamp(c.a, 0.0, 1.0) * 255.0));
        if has(F_TEST_EQUAL) {
            if a8 != d.mode.z {
                discard;
            }
        } else if a8 <= d.mode.z {
            discard;
        }
    }
    if frame.clip.x > 0.5 && i.world.z < frame.clip.y {
        discard;
    }
    return c;
}

// sky.hlsl: the dome follows the camera; its cube lookup turns with the sun
// azimuth (eMaterialSky OnPassBegin scene.dll 0x100b97d0).
struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uvw: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec3<f32>,
};

@vertex
fn vs_sky(v: VIn) -> SkyOut {
    let pw = (frame.sky_world * vec4<f32>(v.pos, 1.0)).xyz;
    var o: SkyOut;
    var clip = frame.view_proj * vec4<f32>(pw, 1.0);
    clip.z = clip.w * 0.999;
    o.clip = clip;
    let dd = normalize(pw + vec3<f32>(0.0, 0.0, 150.0) - frame.eye.xyz);
    let cs = frame.sky.x;
    let sn = frame.sky.y;
    o.uvw = vec3<f32>(dot(dd, vec3<f32>(cs, sn, 0.0)), dd.z, dot(dd, vec3<f32>(sn, -cs, 0.0)));
    o.color = v.color;
    o.world = pw;
    return o;
}

@fragment
fn fs_sky(i: SkyOut) -> @location(0) vec4<f32> {
    let c = textureSample(sky_cube, s_clamp, i.uvw) * i.color;
    // Background layer: blend with alpha test GREATER 0.
    if u32(round(clamp(c.a, 0.0, 1.0) * 255.0)) == 0u {
        discard;
    }
    if frame.clip.x > 0.5 && i.world.z < frame.clip.y {
        discard;
    }
    return c;
}

// shadow/sm.hlsl with CROSS (depth map types): the caster is pushed away
// from the light by its normal and the map texel size, then its depth is
// floored so casters in front of the map are flattened onto it.
struct CasterOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_caster(v: VIn) -> CasterOut {
    var p = v.pos;
    if has(F_WIND) {
        let a = sin(frame.wind.z + v.uv1.y) * v.uv1.x;
        p = vec3<f32>(p.xy + frame.wind.xy * a, p.z);
    }
    let l = frame.light.xyz;
    // Texel length: the world distance the probe matrix moves the point
    // (r_texelLengthScale / 65535 in light depth), doubled at low resolution.
    let probe = frame.texel_tm * vec4<f32>(p, 1.0);
    let texel = length(p - probe.xyz / probe.w) * frame.light.w;
    // Bias by normal (0.5): SMOOTH casters move into the surface, the rest
    // along the light; then by the texel length (1.2, power 1.2).
    let n = v.normal;
    let b = (1.0 - clamp(dot(n, -l), 0.0, 1.0)) * 0.5;
    if (d.mode.w & 1u) != 0u {
        p = p - n * b;
    } else {
        p = p + l * b;
    }
    p = p + pow(texel * 1.2, 1.2) * l;
    var c = frame.light_vp * vec4<f32>(p, 1.0);
    c.z = max(c.z / c.w, 1e-5) * c.w;
    var o: CasterOut;
    o.clip = c;
    o.uv = vec2<f32>(dot(vec3<f32>(v.uv, 1.0), d.uv_x.xyz), dot(vec3<f32>(v.uv, 1.0), d.uv_y.xyz));
    return o;
}

// Casters that are not opaque keep the texels with alpha >= 0.5
// (ALPHAREF 0x7f GREATER; R32F clip(a - 0.5)).
@fragment
fn fs_caster(i: CasterOut) {
    if textureSample(t0, s_point, i.uv).a < 0.5 {
        discard;
    }
}
