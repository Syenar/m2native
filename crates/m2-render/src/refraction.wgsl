// The refraction layer (render.dll 0x1004da00 / 0x1004d800, shader
// postprocess/refraction.hlsl): the sprites of `target refraction` flows
// draw a normal map into a target cleared to 0x008080ff; then, with alpha
// blending off and the alpha test `> 0`, a full-screen pass writes the copy
// of the frame taken before the layer, looked up at the texel shifted by the
// normal's xy times refractionScale (0.05 at run time), wherever the normal's
// alpha times the alpha at the shifted texel is above 0.

struct Refr {
    scale: vec4<f32>,
}

@group(0) @binding(0) var normals: texture_2d<f32>;
@group(0) @binding(1) var scene: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var<uniform> p: Refr;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: VOut;
    o.pos = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    return o;
}

// The frame before the layer, copied out (xPostProcess::Copy).
@fragment
fn fs_copy(i: VOut) -> @location(0) vec4<f32> {
    return textureSample(scene, samp, i.uv);
}

@fragment
fn fs_refract(i: VOut) -> @location(0) vec4<f32> {
    let n = textureSample(normals, samp, i.uv);
    let tc = i.uv + normalize(n.rgb * 2.0 - 1.0).xy * p.scale.x;
    let pn = textureSample(normals, samp, tc);
    let ps = textureSample(scene, samp, tc);
    let k = n.a * pn.a;
    if (k <= 0.0) {
        discard;
    }
    return vec4<f32>(ps.rgb, k);
}
