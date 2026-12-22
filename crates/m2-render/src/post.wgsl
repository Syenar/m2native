// Bloom (render.dll 0x1004bbb0): the frame scaled down by r_bloomScale (4),
// blurred with gauss_blur's seven taps horizontally then vertically, and
// blended over the frame with alpha = the video options' bloom (0.14).

struct Post {
    // One texel of the source, the blur direction, the bloom alpha.
    texel: vec2<f32>,
    dir: vec2<f32>,
    amount: vec4<f32>,
}

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> p: Post;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// One triangle covering the target.
@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: VOut;
    o.pos = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    return o;
}

@fragment
fn fs_copy(i: VOut) -> @location(0) vec4<f32> {
    return textureSample(src, samp, i.uv);
}

// gauss_blur: weights sampleWeight * 0.42427 at whole-texel offsets -3..3.
@fragment
fn fs_blur(i: VOut) -> @location(0) vec4<f32> {
    var w = array<f32, 7>(0.0963, 0.1167, 0.1756, 0.2227, 0.1756, 0.1167, 0.0963);
    var c = vec4<f32>(0.0);
    for (var k = 0; k < 7; k = k + 1) {
        c = c + textureSample(src, samp, i.uv + p.dir * p.texel * f32(k - 3)) * w[k];
    }
    return c;
}

// bloom.hlsl on PC: the blurred colour with alpha = bloom amount, blended
// SRCALPHA / INVSRCALPHA over the frame.
@fragment
fn fs_bloom(i: VOut) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSample(src, samp, i.uv).rgb, p.amount.x);
}
