//! Draw lists and a CPU rasterizer.
//!
//! The interface turns into a flat list of textured quads and fills in
//! screen pixels. A GPU renderer can implement [`Painter`] and draw the same
//! list; [`Canvas`] rasterizes it on the CPU for off-screen shots and tests.

use std::collections::HashMap;

use crate::image::Image;
use crate::widget::Rect;

/// One textured quad. `uv` is `[u0, v0, u1, v1]` in 0..1 texture space
/// (swapped for mirroring), `dst` is `[x0, y0, x1, y1]` in screen pixels,
/// `color` is ARGB multiplied into the texels.
#[derive(Debug, Clone, PartialEq)]
pub struct Quad {
    pub texture: String,
    pub uv: [f32; 4],
    pub dst: [f32; 4],
    pub color: u32,
    pub filtering: bool,
    pub clip: Rect,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DrawCmd {
    Quad(Quad),
    /// A solid colour (ARGB) over `dst`.
    Fill { dst: [f32; 4], color: u32, clip: Rect },
    /// A full RGBA image (a movie frame) stretched over `dst`.
    Image { key: String, dst: [f32; 4], clip: Rect },
}

/// Everything one frame of the interface draws, in order.
#[derive(Debug, Clone, Default)]
pub struct DrawList {
    pub cmds: Vec<DrawCmd>,
}

impl DrawList {
    pub fn quads(&self) -> usize {
        self.cmds.iter().filter(|c| matches!(c, DrawCmd::Quad(_))).count()
    }
}

/// A backend that can draw a [`DrawList`].
pub trait Painter {
    fn paint(&mut self, list: &DrawList, textures: &TextureStore);
}

/// Decoded textures by VFS path (and loose images by key).
#[derive(Debug, Default)]
pub struct TextureStore {
    pub images: HashMap<String, Image>,
}

impl TextureStore {
    pub fn get(&self, key: &str) -> Option<&Image> {
        self.images.get(key)
    }
}

/// CPU target: straight RGBA8, source-over blending.
#[derive(Debug, Clone)]
pub struct Canvas {
    pub image: Image,
}

impl Canvas {
    pub fn new(width: u32, height: u32, background: [u8; 4]) -> Canvas {
        Canvas { image: Image::filled(width, height, background) }
    }

    fn bounds(&self, dst: &[f32; 4], clip: &Rect) -> Option<(i32, i32, i32, i32)> {
        let full = Rect { x: 0, y: 0, w: self.image.width as i32, h: self.image.height as i32 };
        let c = full.intersect(clip);
        let x0 = (dst[0].min(dst[2]).round() as i32).max(c.x);
        let y0 = (dst[1].min(dst[3]).round() as i32).max(c.y);
        let x1 = (dst[0].max(dst[2]).round() as i32).min(c.x + c.w);
        let y1 = (dst[1].max(dst[3]).round() as i32).min(c.y + c.h);
        (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
    }

    fn blend(&mut self, x: i32, y: i32, s: [f32; 4]) {
        let i = (y as usize * self.image.width as usize + x as usize) * 4;
        let d = &mut self.image.rgba[i..i + 4];
        let a = s[3];
        if a <= 0.0 {
            return;
        }
        for k in 0..3 {
            let v = s[k] * a + d[k] as f32 / 255.0 * (1.0 - a);
            d[k] = (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
        let da = d[3] as f32 / 255.0;
        d[3] = ((a + da * (1.0 - a)) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
    }

    fn quad(&mut self, q: &Quad, tex: &Image) {
        let Some((x0, y0, x1, y1)) = self.bounds(&q.dst, &q.clip) else { return };
        let (dw, dh) = (q.dst[2] - q.dst[0], q.dst[3] - q.dst[1]);
        if dw == 0.0 || dh == 0.0 {
            return;
        }
        let tint = argb_f(q.color);
        let (tw, th) = (tex.width as f32, tex.height as f32);
        for y in y0..y1 {
            let fy = (y as f32 + 0.5 - q.dst[1]) / dh;
            let v = q.uv[1] + (q.uv[3] - q.uv[1]) * fy;
            for x in x0..x1 {
                let fx = (x as f32 + 0.5 - q.dst[0]) / dw;
                let u = q.uv[0] + (q.uv[2] - q.uv[0]) * fx;
                let t = if q.filtering { bilinear(tex, u * tw - 0.5, v * th - 0.5) } else { nearest(tex, u * tw, v * th) };
                self.blend(x, y, [t[0] * tint[0], t[1] * tint[1], t[2] * tint[2], t[3] * tint[3]]);
            }
        }
    }

    fn image(&mut self, dst: &[f32; 4], clip: &Rect, img: &Image) {
        let q = Quad { texture: String::new(), uv: [0.0, 0.0, 1.0, 1.0], dst: *dst, color: 0xFFFF_FFFF, filtering: true, clip: *clip };
        self.quad(&q, img);
    }
}

impl Painter for Canvas {
    fn paint(&mut self, list: &DrawList, textures: &TextureStore) {
        for c in &list.cmds {
            match c {
                DrawCmd::Quad(q) => {
                    if let Some(t) = textures.get(&q.texture) {
                        self.quad(q, t);
                    }
                }
                DrawCmd::Fill { dst, color, clip } => {
                    if let Some((x0, y0, x1, y1)) = self.bounds(dst, clip) {
                        let c = argb_f(*color);
                        for y in y0..y1 {
                            for x in x0..x1 {
                                self.blend(x, y, c);
                            }
                        }
                    }
                }
                DrawCmd::Image { key, dst, clip } => {
                    if let Some(img) = textures.get(key) {
                        self.image(dst, clip, img);
                    }
                }
            }
        }
    }
}

/// ARGB to straight RGBA floats.
pub fn argb_f(c: u32) -> [f32; 4] {
    [((c >> 16) & 0xFF) as f32 / 255.0, ((c >> 8) & 0xFF) as f32 / 255.0, (c & 0xFF) as f32 / 255.0, (c >> 24) as f32 / 255.0]
}

fn texel(t: &Image, x: i32, y: i32) -> [f32; 4] {
    let x = x.clamp(0, t.width as i32 - 1) as u32;
    let y = y.clamp(0, t.height as i32 - 1) as u32;
    let p = t.pixel(x, y);
    [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, p[3] as f32 / 255.0]
}

fn nearest(t: &Image, x: f32, y: f32) -> [f32; 4] {
    texel(t, x.floor() as i32, y.floor() as i32)
}

fn bilinear(t: &Image, x: f32, y: f32) -> [f32; 4] {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (ix, iy) = (x0 as i32, y0 as i32);
    let a = texel(t, ix, iy);
    let b = texel(t, ix + 1, iy);
    let c = texel(t, ix, iy + 1);
    let d = texel(t, ix + 1, iy + 1);
    // Interpolate premultiplied so transparent texels do not bleed colour.
    let mut out = [0.0; 4];
    let w = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
    for (p, w) in [a, b, c, d].iter().zip(w) {
        for k in 0..3 {
            out[k] += p[k] * p[3] * w;
        }
        out[3] += p[3] * w;
    }
    let a = out[3];
    if a > 0.0 {
        for v in out.iter_mut().take(3) {
            *v /= a;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_tints_and_blends() {
        let mut store = TextureStore::default();
        store.images.insert("t".into(), Image::filled(2, 2, [255, 255, 255, 255]));
        let mut c = Canvas::new(4, 4, [0, 0, 0, 255]);
        let full = Rect { x: 0, y: 0, w: 4, h: 4 };
        let list = DrawList {
            cmds: vec![DrawCmd::Quad(Quad { texture: "t".into(), uv: [0.0, 0.0, 1.0, 1.0], dst: [1.0, 1.0, 3.0, 3.0], color: 0x80FF0000, filtering: false, clip: full })],
        };
        c.paint(&list, &store);
        assert_eq!(c.image.pixel(0, 0), [0, 0, 0, 255]);
        let p = c.image.pixel(1, 1);
        assert!((127..=129).contains(&p[0]) && p[1] == 0 && p[2] == 0, "{p:?}");
    }
}
