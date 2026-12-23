//! Decoded pictures and their conversion to RGBA the way the game's pixel
//! shader does it.
//!
//! rk_theora uploads the whole coded frame into an L8 luma texture and an
//! A8L8 chroma texture (L = Cb, A = Cr), samples both bilinearly with clamped
//! addressing and converts with the ps_2_0 shader stored at 0x1005e0f8
//! (RVA 0x5e0f8) of rk_theora.dll (BT.601, studio range). The quad is placed so
//! luma texels map 1:1 to pixels, which puts each chroma sample at the centre
//! of its 2x2 luma block. [`YuvFrame::to_rgba`] reproduces that at native size.

/// Constants of the conversion shader: `rgb = Cr * C0.xyz + Y * C0.w + Cb * C1.xyz + C2`.
pub const SHADER_C0: [f32; 4] = [1.596, -0.8129, 1e-8, 1.164];
pub const SHADER_C1: [f32; 4] = [1e-8, -0.3917, 2.017, 0.0];
pub const SHADER_C2: [f32; 4] = [-0.874_164_7, 0.531_626_64, -1.085_490_2, 0.0];

/// A rectangle in pixels, rows counted from the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// One decoded picture: three planes, rows top-down, tightly packed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct YuvFrame {
    pub width: u32,
    pub height: u32,
    pub chroma_width: u32,
    pub chroma_height: u32,
    pub y: Vec<u8>,
    pub cb: Vec<u8>,
    pub cr: Vec<u8>,
}

impl YuvFrame {
    /// Chroma decimation shifts (horizontal, vertical).
    pub fn chroma_shift(&self) -> (u32, u32) {
        let xs = if self.chroma_width < self.width { 1 } else { 0 };
        let ys = if self.chroma_height < self.height { 1 } else { 0 };
        (xs, ys)
    }

    /// The planes of a region as I420/I422/I444 (the layout `ffmpeg -f rawvideo`
    /// writes). The chroma of an odd edge is rounded up, as ffmpeg does.
    pub fn region_planes(&self, r: Rect) -> [Vec<u8>; 3] {
        let (xs, ys) = self.chroma_shift();
        let cut = |src: &[u8], stride: u32, x: u32, y: u32, w: u32, h: u32| {
            let mut out = Vec::with_capacity((w * h) as usize);
            for row in y..y + h {
                let s = (row * stride + x) as usize;
                out.extend_from_slice(&src[s..s + w as usize]);
            }
            out
        };
        let cw = (r.width + (1 << xs) - 1) >> xs;
        let ch = (r.height + (1 << ys) - 1) >> ys;
        [
            cut(&self.y, self.width, r.x, r.y, r.width, r.height),
            cut(&self.cb, self.chroma_width, r.x >> xs, r.y >> ys, cw, ch),
            cut(&self.cr, self.chroma_width, r.x >> xs, r.y >> ys, cw, ch),
        ]
    }

    /// The whole coded frame as RGBA8, the way the game shows it at 1:1.
    pub fn to_rgba(&self) -> Vec<u8> {
        self.to_rgba_region(Rect { x: 0, y: 0, width: self.width, height: self.height })
    }

    /// Part of the frame as RGBA8. Chroma is still sampled as for the whole
    /// frame, so a region matches the same pixels of [`YuvFrame::to_rgba`].
    pub fn to_rgba_region(&self, r: Rect) -> Vec<u8> {
        let (xs, ys) = self.chroma_shift();
        let (cw, ch) = (self.chroma_width as i32, self.chroma_height as i32);
        // Bilinear taps for a luma coordinate: sample at (p + 0.5) / 2^s - 0.5.
        let taps = |p: u32, s: u32, n: i32| -> (usize, usize, f32) {
            if s == 0 {
                return (p as usize, p as usize, 0.0);
            }
            let c = (p as f32 + 0.5) / (1 << s) as f32 - 0.5;
            let i0 = c.floor();
            let f = c - i0;
            let i0 = i0 as i32;
            (i0.clamp(0, n - 1) as usize, (i0 + 1).clamp(0, n - 1) as usize, f)
        };
        let xt: Vec<(usize, usize, f32)> = (r.x..r.x + r.width).map(|x| taps(x, xs, cw)).collect();
        let mut out = Vec::with_capacity((r.width * r.height * 4) as usize);
        let k = 1.0f32 / 255.0;
        for y in r.y..r.y + r.height {
            let (y0, y1, fy) = taps(y, ys, ch);
            let cwu = cw as usize;
            let (cb0, cb1) = (&self.cb[y0 * cwu..(y0 + 1) * cwu], &self.cb[y1 * cwu..(y1 + 1) * cwu]);
            let (cr0, cr1) = (&self.cr[y0 * cwu..(y0 + 1) * cwu], &self.cr[y1 * cwu..(y1 + 1) * cwu]);
            let lum = &self.y[(y * self.width) as usize..((y + 1) * self.width) as usize];
            for (i, &(x0, x1, fx)) in xt.iter().enumerate() {
                let bil = |a0: &[u8], a1: &[u8]| {
                    let top = a0[x0] as f32 * (1.0 - fx) + a0[x1] as f32 * fx;
                    let bot = a1[x0] as f32 * (1.0 - fx) + a1[x1] as f32 * fx;
                    (top * (1.0 - fy) + bot * fy) * k
                };
                let cb = bil(cb0, cb1);
                let cr = bil(cr0, cr1);
                let l = lum[(r.x as usize) + i] as f32 * k;
                for c in 0..3 {
                    let v = cr * SHADER_C0[c];
                    let v = l * SHADER_C0[3] + v;
                    let v = cb * SHADER_C1[c] + v;
                    let v = v + SHADER_C2[c];
                    out.push((v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                }
                out.push(255);
            }
        }
        out
    }
}

/// Where the fullscreen video lands on a render target: the integer
/// letterbox fit of 0x1000ffc0 (coded frame aspect, centred). The game then
/// draws the quad half a pixel off, which shifts the image one pixel right
/// and down (0x10010080).
pub fn letterbox(frame_w: u32, frame_h: u32, target_w: u32, target_h: u32) -> Rect {
    let (fw, fh, tw, th) = (frame_w as i32, frame_h as i32, target_w as i32, target_h as i32);
    if (tw as f32 / th as f32) <= (fw as f32 / fh as f32) {
        let h = fh * tw / fw;
        Rect { x: 0, y: ((th - h) / 2) as u32, width: tw as u32, height: h as u32 }
    } else {
        let w = fw * th / fh;
        Rect { x: ((tw - w) / 2) as u32, y: 0, width: w as u32, height: th as u32 }
    }
}

/// Encodes RGBA8 pixels as a PNG file (for tools; no filtering).
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    use std::io::Write;
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(data);
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc.sum().to_be_bytes());
    }
    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    for row in rgba.chunks_exact(width as usize * 4).take(height as usize) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(&raw).expect("in-memory write");
    let idat = z.finish().expect("in-memory write");
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(w: u32, h: u32, y: u8, cb: u8, cr: u8) -> YuvFrame {
        YuvFrame {
            width: w,
            height: h,
            chroma_width: w / 2,
            chroma_height: h / 2,
            y: vec![y; (w * h) as usize],
            cb: vec![cb; (w * h / 4) as usize],
            cr: vec![cr; (w * h / 4) as usize],
        }
    }

    #[test]
    fn studio_range_extremes() {
        assert_eq!(&flat(4, 4, 16, 128, 128).to_rgba()[..4], &[0, 0, 0, 255]);
        assert_eq!(&flat(4, 4, 235, 128, 128).to_rgba()[..4], &[255, 255, 255, 255]);
        let red = flat(4, 4, 81, 90, 240).to_rgba();
        assert!(red[0] > 250 && red[1] < 5 && red[2] < 5, "{:?}", &red[..4]);
    }

    #[test]
    fn chroma_is_sampled_at_block_centres() {
        let mut f = flat(8, 2, 128, 128, 128);
        // Chroma columns 0..4: 0, 100, 200, 255 (one chroma row).
        f.cr = vec![0, 100, 200, 255];
        f.chroma_height = 1;
        f.height = 2;
        f.y = vec![128; 16];
        f.cb = vec![128; 4];
        // Pixel 2 takes 3/4 of chroma 1 and 1/4 of chroma 0; pixel 3 3/4 of 1, 1/4 of 2.
        let rgba = f.to_rgba();
        let r = |x: usize| rgba[x * 4];
        let ry = |cr: f32| ((128.0 / 255.0 * 1.164 + cr / 255.0 * 1.596 - 0.8741647f32).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        for (x, cr) in [(0, 0.0), (1, 25.0), (2, 75.0), (3, 125.0), (7, 255.0)] {
            assert!((r(x) as i32 - ry(cr) as i32).abs() <= 1, "pixel {x}: {} vs {}", r(x), ry(cr));
        }
    }

    #[test]
    fn letterbox_fits_like_the_game() {
        assert_eq!(letterbox(1024, 576, 1024, 768), Rect { x: 0, y: 96, width: 1024, height: 576 });
        assert_eq!(letterbox(1024, 576, 1920, 1200), Rect { x: 0, y: 60, width: 1920, height: 1080 });
        assert_eq!(letterbox(800, 448, 2560, 1080), Rect { x: 316, y: 0, width: 1928, height: 1080 });
    }

    #[test]
    fn png_has_signature_and_chunks() {
        let png = encode_png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }

    #[test]
    fn region_planes_round_chroma_up() {
        let f = flat(16, 16, 1, 2, 3);
        let [y, cb, cr] = f.region_planes(Rect { x: 0, y: 0, width: 16, height: 15 });
        assert_eq!((y.len(), cb.len(), cr.len()), (240, 64, 64));
    }
}
