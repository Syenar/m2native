//! CPU images: DDS (DXT1/3/5 and plain RGB/RGBA/luminance), BMP and TGA
//! decoding to RGBA8, and a PNG writer for off-screen shots.

use std::io::Write;

/// A straight (non-premultiplied) RGBA8 image, rows top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Why an image could not be decoded.
#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    #[error("unsupported image format: {0}")]
    Unsupported(String),
    #[error("truncated image data")]
    Truncated,
}

impl Image {
    pub fn new(width: u32, height: u32) -> Image {
        Image { width, height, rgba: vec![0; width as usize * height as usize * 4] }
    }

    pub fn filled(width: u32, height: u32, rgba: [u8; 4]) -> Image {
        let mut img = Image::new(width, height);
        for px in img.rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&rgba);
        }
        img
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }

    /// Decode by content: `DDS ` magic, `BM` magic, otherwise TGA.
    pub fn decode(data: &[u8]) -> Result<Image, ImageError> {
        if data.starts_with(b"DDS ") {
            decode_dds(data)
        } else if data.starts_with(b"BM") {
            decode_bmp(data)
        } else {
            decode_tga(data)
        }
    }

    /// Encode as an RGBA8 PNG (no filtering, zlib level 6).
    pub fn to_png(&self) -> Vec<u8> {
        let mut raw = Vec::with_capacity((self.width as usize * 4 + 1) * self.height as usize);
        for row in self.rgba.chunks_exact(self.width as usize * 4) {
            raw.push(0);
            raw.extend_from_slice(row);
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
        z.write_all(&raw).expect("in-memory write");
        let idat = z.finish().expect("in-memory write");
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&self.width.to_be_bytes());
        ihdr.extend_from_slice(&self.height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        chunk(&mut out, b"IDAT", &idat);
        chunk(&mut out, b"IEND", &[]);
        out
    }
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, t) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn u16le(d: &[u8], o: usize) -> Result<u16, ImageError> {
    d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or(ImageError::Truncated)
}

fn u32le(d: &[u8], o: usize) -> Result<u32, ImageError> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or(ImageError::Truncated)
}

/// Top mip level of a DDS file.
fn decode_dds(d: &[u8]) -> Result<Image, ImageError> {
    let height = u32le(d, 12)?;
    let width = u32le(d, 16)?;
    let pf_flags = u32le(d, 80)?;
    let fourcc = d.get(84..88).ok_or(ImageError::Truncated)?;
    let body = d.get(128..).ok_or(ImageError::Truncated)?;
    let mut img = Image::new(width, height);
    if pf_flags & 0x4 != 0 {
        let kind = match fourcc {
            b"DXT1" => 1,
            b"DXT2" | b"DXT3" => 3,
            b"DXT4" | b"DXT5" => 5,
            _ => return Err(ImageError::Unsupported(format!("DDS fourcc {}", String::from_utf8_lossy(fourcc)))),
        };
        let block = if kind == 1 { 8 } else { 16 };
        let (bw, bh) = (width.div_ceil(4) as usize, height.div_ceil(4) as usize);
        if body.len() < bw * bh * block {
            return Err(ImageError::Truncated);
        }
        for by in 0..bh {
            for bx in 0..bw {
                let blk = &body[(by * bw + bx) * block..][..block];
                let px = match kind {
                    1 => bc1(blk, true),
                    3 => {
                        let mut p = bc1(&blk[8..], false);
                        for (i, q) in p.iter_mut().enumerate() {
                            let a = (blk[i / 2] >> ((i % 2) * 4)) & 0xF;
                            q[3] = a * 17;
                        }
                        p
                    }
                    _ => {
                        let mut p = bc1(&blk[8..], false);
                        let a = bc4(&blk[..8]);
                        for (q, a) in p.iter_mut().zip(a) {
                            q[3] = a;
                        }
                        p
                    }
                };
                for (i, c) in px.iter().enumerate() {
                    let (x, y) = (bx * 4 + i % 4, by * 4 + i / 4);
                    if x < width as usize && y < height as usize {
                        let o = (y * width as usize + x) * 4;
                        img.rgba[o..o + 4].copy_from_slice(c);
                    }
                }
            }
        }
        return Ok(img);
    }
    let bits = u32le(d, 88)? as usize;
    let masks = [u32le(d, 92)?, u32le(d, 96)?, u32le(d, 100)?, u32le(d, 104)?];
    let alpha = pf_flags & 0x3 != 0;
    let lum = pf_flags & 0x20000 != 0;
    let alpha_only = pf_flags & 0x2 != 0 && pf_flags & 0x40 == 0 && !lum;
    if !(bits == 8 || bits == 16 || bits == 24 || bits == 32) {
        return Err(ImageError::Unsupported(format!("DDS {bits}-bit pixels")));
    }
    let bpp = bits / 8;
    let pitch = width as usize * bpp;
    if body.len() < pitch * height as usize {
        return Err(ImageError::Truncated);
    }
    let field = |v: u32, m: u32| -> u8 {
        if m == 0 {
            return 0;
        }
        let shift = m.trailing_zeros();
        let max = m >> shift;
        (((v & m) >> shift) * 255 / max) as u8
    };
    for y in 0..height as usize {
        for x in 0..width as usize {
            let p = &body[y * pitch + x * bpp..][..bpp];
            let v = p.iter().rev().fold(0u32, |a, &b| (a << 8) | b as u32);
            let o = (y * width as usize + x) * 4;
            let px = if alpha_only {
                [255, 255, 255, field(v, masks[3])]
            } else if lum {
                let l = field(v, masks[0]);
                [l, l, l, if alpha { field(v, masks[3]) } else { 255 }]
            } else {
                [field(v, masks[0]), field(v, masks[1]), field(v, masks[2]), if alpha { field(v, masks[3]) } else { 255 }]
            };
            img.rgba[o..o + 4].copy_from_slice(&px);
        }
    }
    Ok(img)
}

fn rgb565(c: u16) -> [u8; 4] {
    let r = ((c >> 11) & 31) as u32;
    let g = ((c >> 5) & 63) as u32;
    let b = (c & 31) as u32;
    [((r * 527 + 23) >> 6) as u8, ((g * 259 + 33) >> 6) as u8, ((b * 527 + 23) >> 6) as u8, 255]
}

/// Colour block of BC1/2/3. `one_bit_alpha` enables the BC1 three-colour
/// mode with transparent black.
fn bc1(b: &[u8], one_bit_alpha: bool) -> [[u8; 4]; 16] {
    let c0 = u16::from_le_bytes([b[0], b[1]]);
    let c1 = u16::from_le_bytes([b[2], b[3]]);
    let (p0, p1) = (rgb565(c0), rgb565(c1));
    let mix = |a: u8, b: u8, wa: u32, wb: u32, d: u32| ((a as u32 * wa + b as u32 * wb) / d) as u8;
    let mut pal = [p0, p1, [0; 4], [0; 4]];
    if c0 > c1 || !one_bit_alpha {
        for k in 0..3 {
            pal[2][k] = mix(p0[k], p1[k], 2, 1, 3);
            pal[3][k] = mix(p0[k], p1[k], 1, 2, 3);
        }
        pal[2][3] = 255;
        pal[3][3] = 255;
    } else {
        for k in 0..3 {
            pal[2][k] = mix(p0[k], p1[k], 1, 1, 2);
        }
        pal[2][3] = 255;
        pal[3] = [0, 0, 0, 0];
    }
    let bits = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
    let mut out = [[0u8; 4]; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = pal[((bits >> (2 * i)) & 3) as usize];
    }
    out
}

/// Interpolated alpha block of BC3.
fn bc4(b: &[u8]) -> [u8; 16] {
    let (a0, a1) = (b[0] as u32, b[1] as u32);
    let mut pal = [a0, a1, 0, 0, 0, 0, 0, 0];
    if a0 > a1 {
        for k in 1..7 {
            pal[k + 1] = ((7 - k as u32) * a0 + k as u32 * a1) / 7;
        }
    } else {
        for k in 1..5 {
            pal[k + 1] = ((5 - k as u32) * a0 + k as u32 * a1) / 5;
        }
        pal[6] = 0;
        pal[7] = 255;
    }
    let bits = b[2..8].iter().rev().fold(0u64, |a, &x| (a << 8) | x as u64);
    let mut out = [0u8; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = pal[((bits >> (3 * i)) & 7) as usize] as u8;
    }
    out
}

/// Uncompressed BMP: 8-bit paletted, 24 and 32 bit.
fn decode_bmp(d: &[u8]) -> Result<Image, ImageError> {
    let off = u32le(d, 10)? as usize;
    let hsize = u32le(d, 14)? as usize;
    let width = u32le(d, 18)? as i32;
    let height = u32le(d, 22)? as i32;
    let bits = u16le(d, 28)? as usize;
    let comp = u32le(d, 30)?;
    if comp != 0 && comp != 3 {
        return Err(ImageError::Unsupported(format!("BMP compression {comp}")));
    }
    let (w, h) = (width.unsigned_abs(), height.unsigned_abs());
    let bottom_up = height > 0;
    let stride = (w as usize * bits).div_ceil(32) * 4;
    let palette = d.get(14 + hsize..off).unwrap_or(&[]);
    let mut img = Image::new(w, h);
    for y in 0..h as usize {
        let sy = if bottom_up { h as usize - 1 - y } else { y };
        let row = d.get(off + sy * stride..off + sy * stride + stride).ok_or(ImageError::Truncated)?;
        for x in 0..w as usize {
            let px = match bits {
                8 => {
                    let i = row[x] as usize * 4;
                    let p = palette.get(i..i + 4).ok_or(ImageError::Truncated)?;
                    [p[2], p[1], p[0], 255]
                }
                24 => [row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255],
                32 => [row[x * 4 + 2], row[x * 4 + 1], row[x * 4], 255],
                _ => return Err(ImageError::Unsupported(format!("BMP {bits}-bit"))),
            };
            let o = (y * w as usize + x) * 4;
            img.rgba[o..o + 4].copy_from_slice(&px);
        }
    }
    Ok(img)
}

/// TGA: uncompressed or RLE true colour, 24 or 32 bit.
fn decode_tga(d: &[u8]) -> Result<Image, ImageError> {
    let idlen = *d.first().ok_or(ImageError::Truncated)? as usize;
    let kind = *d.get(2).ok_or(ImageError::Truncated)?;
    if kind != 2 && kind != 10 {
        return Err(ImageError::Unsupported(format!("TGA type {kind}")));
    }
    let w = u16le(d, 12)? as usize;
    let h = u16le(d, 14)? as usize;
    let bpp = *d.get(16).ok_or(ImageError::Truncated)? as usize / 8;
    let top_down = d.get(17).is_some_and(|b| b & 0x20 != 0);
    if bpp != 3 && bpp != 4 {
        return Err(ImageError::Unsupported(format!("TGA {}-bit", bpp * 8)));
    }
    let mut src = 18 + idlen;
    let mut px = Vec::with_capacity(w * h);
    while px.len() < w * h {
        let read = |o: usize| -> Result<[u8; 4], ImageError> {
            let p = d.get(o..o + bpp).ok_or(ImageError::Truncated)?;
            Ok([p[2], p[1], p[0], if bpp == 4 { p[3] } else { 255 }])
        };
        if kind == 2 {
            px.push(read(src)?);
            src += bpp;
        } else {
            let head = *d.get(src).ok_or(ImageError::Truncated)? as usize;
            src += 1;
            let n = (head & 0x7F) + 1;
            if head & 0x80 != 0 {
                let p = read(src)?;
                src += bpp;
                px.extend(std::iter::repeat_n(p, n));
            } else {
                for _ in 0..n {
                    px.push(read(src)?);
                    src += bpp;
                }
            }
        }
    }
    let mut img = Image::new(w as u32, h as u32);
    for y in 0..h {
        let sy = if top_down { y } else { h - 1 - y };
        for x in 0..w {
            let o = (y * w + x) * 4;
            img.rgba[o..o + 4].copy_from_slice(&px[sy * w + x]);
        }
    }
    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bc1_endpoints() {
        // c0 = white, c1 = black, all texels index 1 (black) except first (0).
        let blk = [0xFF, 0xFF, 0x00, 0x00, 0b0101_0100, 0x55, 0x55, 0x55];
        let p = bc1(&blk, true);
        assert_eq!(p[0], [255, 255, 255, 255]);
        assert_eq!(p[1], [0, 0, 0, 255]);
    }

    #[test]
    fn png_roundtrip_header() {
        let png = Image::filled(3, 2, [1, 2, 3, 4]).to_png();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    }
}
