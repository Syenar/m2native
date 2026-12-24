//! A small software painter for egui's triangle meshes, so that the launcher
//! window needs no GPU: it draws into the `0x00RRGGBB` pixels softbuffer
//! shows. Colours are egui's premultiplied sRGB, blended in that space.

use std::collections::HashMap;

use egui::epaint::textures::TexturesDelta;
use egui::epaint::{ClippedPrimitive, ImageData, Mesh, Primitive, TextureId, Vertex};

/// One texture's premultiplied RGBA texels.
struct Texture {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
}

#[derive(Default)]
pub struct Textures {
    map: HashMap<TextureId, Texture>,
}

impl Textures {
    /// Apply the new and changed textures of a frame (before painting it).
    pub fn set(&mut self, delta: &TexturesDelta) {
        for (id, deltas) in &delta.set {
            for d in deltas {
                let ImageData::Color(img) = &d.image;
                let [w, h] = img.resolution();
                let src: Vec<[u8; 4]> = img.pixels().iter().map(|c| c.to_array()).collect();
                match d.pos {
                    None => {
                        self.map.insert(*id, Texture { w, h, px: src });
                    }
                    Some([x0, y0]) => {
                        if let Some(t) = self.map.get_mut(id) {
                            for y in 0..h {
                                for x in 0..w {
                                    if x0 + x < t.w && y0 + y < t.h {
                                        t.px[(y0 + y) * t.w + x0 + x] = src[y * w + x];
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// Drop the textures freed by a frame (after painting it); the frame's
    /// deltas are then handled.
    pub fn free(&mut self, mut delta: TexturesDelta) {
        for id in &delta.free {
            self.map.remove(id);
        }
        delta.clear();
    }

    /// Bilinear sample at normalized (u, v), clamped to the edges; opaque
    /// white for a texture that is not there.
    fn sample(&self, id: TextureId, u: f32, v: f32) -> [f32; 4] {
        let Some(t) = self.map.get(&id) else { return [255.0; 4] };
        if t.w == 0 || t.h == 0 {
            return [255.0; 4];
        }
        let fx = (u * t.w as f32 - 0.5).clamp(0.0, (t.w - 1) as f32);
        let fy = (v * t.h as f32 - 0.5).clamp(0.0, (t.h - 1) as f32);
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(t.w - 1), (y0 + 1).min(t.h - 1));
        let (ax, ay) = (fx - x0 as f32, fy - y0 as f32);
        let p = |x: usize, y: usize| t.px[y * t.w + x];
        let (a, b, c, d) = (p(x0, y0), p(x1, y0), p(x0, y1), p(x1, y1));
        let mut out = [0.0; 4];
        for i in 0..4 {
            let top = a[i] as f32 + (b[i] as f32 - a[i] as f32) * ax;
            let bot = c[i] as f32 + (d[i] as f32 - c[i] as f32) * ax;
            out[i] = top + (bot - top) * ay;
        }
        out
    }
}

/// Clear `buf` (`w` × `h`) to `bg` and paint the primitives over it;
/// `ppp` is egui's pixels per point.
pub fn paint(buf: &mut [u32], w: usize, h: usize, bg: [u8; 3], prims: &[ClippedPrimitive], ppp: f32, tex: &Textures) {
    let fill = (bg[0] as u32) << 16 | (bg[1] as u32) << 8 | bg[2] as u32;
    buf.iter_mut().for_each(|p| *p = fill);
    for p in prims {
        let Primitive::Mesh(mesh) = &p.primitive else { continue };
        let c = p.clip_rect;
        let clip = [
            ((c.min.x * ppp).round().max(0.0) as usize).min(w),
            ((c.min.y * ppp).round().max(0.0) as usize).min(h),
            ((c.max.x * ppp).round().max(0.0) as usize).min(w),
            ((c.max.y * ppp).round().max(0.0) as usize).min(h),
        ];
        paint_mesh(buf, w, mesh, clip, ppp, tex);
    }
}

fn paint_mesh(buf: &mut [u32], w: usize, mesh: &Mesh, clip: [usize; 4], ppp: f32, tex: &Textures) {
    for tri in mesh.indices.chunks_exact(3) {
        let v = |i: u32| mesh.vertices.get(i as usize);
        let (Some(a), Some(b), Some(c)) = (v(tri[0]), v(tri[1]), v(tri[2])) else { continue };
        triangle(buf, w, [a, b, c], clip, ppp, mesh.texture_id, tex);
    }
}

/// The fill rule for an edge exactly through a pixel centre: of two
/// triangles sharing an edge (opposite directions), exactly one takes it.
fn owns(dx: f32, dy: f32) -> bool {
    dy > 0.0 || (dy == 0.0 && dx < 0.0)
}

fn triangle(buf: &mut [u32], w: usize, v: [&Vertex; 3], clip: [usize; 4], ppp: f32, id: TextureId, tex: &Textures) {
    let p = v.map(|v| (v.pos.x * ppp, v.pos.y * ppp));
    let edge = |a: (f32, f32), b: (f32, f32), x: f32, y: f32| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
    let mut idx = [0usize, 1, 2];
    let mut area = edge(p[0], p[1], p[2].0, p[2].1);
    if area.abs() < 1e-6 {
        return;
    }
    if area < 0.0 {
        idx = [0, 2, 1];
        area = -area;
    }
    let (p0, p1, p2) = (p[idx[0]], p[idx[1]], p[idx[2]]);
    let (v0, v1, v2) = (v[idx[0]], v[idx[1]], v[idx[2]]);
    let min_x = p0.0.min(p1.0).min(p2.0).floor().max(clip[0] as f32) as usize;
    let max_x = (p0.0.max(p1.0).max(p2.0).ceil() as usize).min(clip[2]);
    let min_y = p0.1.min(p1.1).min(p2.1).floor().max(clip[1] as f32) as usize;
    let max_y = (p0.1.max(p1.1).max(p2.1).ceil() as usize).min(clip[3]);
    // Edges opposite each vertex: (p1→p2), (p2→p0), (p0→p1).
    let own = [owns(p2.0 - p1.0, p2.1 - p1.1), owns(p0.0 - p2.0, p0.1 - p2.1), owns(p1.0 - p0.0, p1.1 - p0.1)];
    let col = |c: egui::Color32| c.to_array().map(|x| x as f32);
    let (c0, c1, c2) = (col(v0.color), col(v1.color), col(v2.color));
    for y in min_y..max_y {
        let py = y as f32 + 0.5;
        for x in min_x..max_x {
            let px = x as f32 + 0.5;
            let e = [edge(p1, p2, px, py), edge(p2, p0, px, py), edge(p0, p1, px, py)];
            if (0..3).any(|i| e[i] < 0.0 || (e[i] == 0.0 && !own[i])) {
                continue;
            }
            let (l0, l1, l2) = (e[0] / area, e[1] / area, e[2] / area);
            let u = l0 * v0.uv.x + l1 * v1.uv.x + l2 * v2.uv.x;
            let t = l0 * v0.uv.y + l1 * v1.uv.y + l2 * v2.uv.y;
            let s = tex.sample(id, u, t);
            let mut src = [0.0f32; 4];
            for i in 0..4 {
                src[i] = (l0 * c0[i] + l1 * c1[i] + l2 * c2[i]) * s[i] / 255.0;
            }
            let d = &mut buf[y * w + x];
            let inv = 1.0 - src[3] / 255.0;
            let dst = [(*d >> 16) & 0xff, (*d >> 8) & 0xff, *d & 0xff].map(|c| c as f32);
            let ch = |i: usize| (src[i] + dst[i] * inv).round().clamp(0.0, 255.0) as u32;
            *d = ch(0) << 16 | ch(1) << 8 | ch(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, Color32, Rect};

    fn quad(rect: Rect, color: Color32) -> ClippedPrimitive {
        let mut m = Mesh::default();
        m.add_colored_rect(rect, color);
        ClippedPrimitive { clip_rect: Rect::EVERYTHING, primitive: Primitive::Mesh(m) }
    }

    #[test]
    fn a_rectangle_covers_its_pixels_once() {
        let mut buf = vec![0u32; 8 * 6];
        let half = Color32::from_rgba_premultiplied(100, 0, 0, 128);
        paint(&mut buf, 8, 6, [0, 0, 0], &[quad(Rect::from_min_max(pos2(2.0, 1.0), pos2(6.0, 4.0)), half)], 1.0, &Textures::default());
        for y in 0..6 {
            for x in 0..8 {
                let inside = (2..6).contains(&x) && (1..4).contains(&y);
                // Blended once along the diagonal too: no seam.
                assert_eq!(buf[y * 8 + x], if inside { 100 << 16 } else { 0 }, "({x}, {y})");
            }
        }
    }

    #[test]
    fn translucent_colours_blend_over_the_background() {
        let mut buf = vec![0u32; 4];
        let c = Color32::from_rgba_premultiplied(0, 0, 128, 128);
        paint(&mut buf, 2, 2, [200, 200, 200], &[quad(Rect::from_min_max(pos2(0.0, 0.0), pos2(2.0, 2.0)), c)], 1.0, &Textures::default());
        // 200 × (1 − 128/255) = 99.6 → 100; blue 128 + 100.
        assert_eq!(buf[0], 100 << 16 | 100 << 8 | 228);
    }

    #[test]
    fn the_clip_rectangle_and_scale_apply() {
        let mut buf = vec![0u32; 8 * 8];
        let mut p = quad(Rect::from_min_max(pos2(0.0, 0.0), pos2(4.0, 4.0)), Color32::WHITE);
        p.clip_rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 4.0));
        paint(&mut buf, 8, 8, [0, 0, 0], &[p], 2.0, &Textures::default());
        let lit = buf.iter().filter(|&&c| c == 0xffffff).count();
        // Points scaled by 2: the clip leaves 2 × 8 pixels.
        assert_eq!(lit, 16);
    }

    #[test]
    fn textures_are_sampled_and_patched() {
        let mut t = Textures::default();
        let id = TextureId::Managed(7);
        let img = egui::ColorImage::new([2, 1], vec![Color32::RED, Color32::BLUE]);
        let mut delta = TexturesDelta::default();
        delta.push(id, egui::epaint::ImageDelta::full(img, egui::TextureOptions::NEAREST));
        t.set(&delta);
        t.free(delta);
        assert_eq!(t.sample(id, 0.25, 0.5), [255.0, 0.0, 0.0, 255.0]);
        let mut patch = TexturesDelta::default();
        let green = egui::ColorImage::new([1, 1], vec![Color32::GREEN]);
        patch.push(id, egui::epaint::ImageDelta::partial([1, 0], green, egui::TextureOptions::NEAREST));
        t.set(&patch);
        t.free(patch);
        assert_eq!(t.sample(id, 0.75, 0.5), [0.0, 255.0, 0.0, 255.0]);
        let mut gone = TexturesDelta::default();
        gone.free(id);
        t.free(gone);
        assert_eq!(t.sample(id, 0.75, 0.5), [255.0; 4]);
    }
}
