//! Theora I video: the three headers and the frame decoder.
//!
//! Written from the Theora I specification and checked against what
//! rk_theora.dll does (it carries libtheora 1.0 behind the legacy
//! `theora_decode_*` API, see docs/video.md). Post-processing is left off,
//! as in the game: rk_theora never calls the decoder control that would
//! switch it on.

mod decoder;
mod huffman;
mod idct;

pub use decoder::{Decoder, FrameKind};

use crate::bits::{ilog, BitReader};
use huffman::HuffTable;

/// Errors from the Theora headers and packets.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TheoraError {
    #[error("not a Theora {0} header")]
    NotHeader(&'static str),
    #[error("bad Theora header: {0}")]
    BadHeader(&'static str),
    #[error("Theora version {0}.{1}.{2} is not supported")]
    Version(u8, u8, u8),
    #[error("a header packet was passed as frame data")]
    HeaderPacket,
    #[error("bad Theora frame: {0}")]
    BadFrame(&'static str),
}

/// Chroma subsampling of a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// Chroma halved both ways; the only format rk_theora accepts.
    Yuv420,
    Yuv422,
    Yuv444,
}

impl PixelFormat {
    /// (horizontal, vertical) chroma decimation as shifts.
    pub fn chroma_shift(self) -> (u32, u32) {
        match self {
            PixelFormat::Yuv420 => (1, 1),
            PixelFormat::Yuv422 => (1, 0),
            PixelFormat::Yuv444 => (0, 0),
        }
    }
}

/// The identification header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub version: (u8, u8, u8),
    /// Coded frame size in pixels, a multiple of 16. This is what the game
    /// uploads and shows.
    pub frame_width: u32,
    pub frame_height: u32,
    /// The picture region inside the coded frame.
    pub pic_width: u32,
    pub pic_height: u32,
    pub pic_x: u32,
    /// Offset of the picture from the *bottom* of the coded frame, as stored.
    pub pic_y: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub aspect_num: u32,
    pub aspect_den: u32,
    pub colorspace: u8,
    pub nominal_bitrate: u32,
    pub quality: u8,
    pub keyframe_granule_shift: u8,
    pub pixel_format: PixelFormat,
}

impl Info {
    /// Row of the picture's top edge counted from the top of the coded frame.
    pub fn pic_top(&self) -> u32 {
        self.frame_height - self.pic_y - self.pic_height
    }

    /// Seconds per frame.
    pub fn frame_duration(&self) -> f64 {
        self.fps_den as f64 / self.fps_num as f64
    }

    /// Splits a granule position into (keyframe number, frames since it).
    pub fn split_granule(&self, granulepos: i64) -> Option<(u64, u64)> {
        if granulepos < 0 {
            return None;
        }
        let shift = self.keyframe_granule_shift as u32;
        let iframe = (granulepos as u64) >> shift;
        let pframe = (granulepos as u64) & ((1u64 << shift) - 1);
        Some((iframe, pframe))
    }

    /// Zero-based index of the frame a granule position belongs to.
    /// Streams from 3.2.1 on count frames from one, 3.2.0 from zero.
    pub fn granule_frame(&self, granulepos: i64) -> Option<u64> {
        let (i, p) = self.split_granule(granulepos)?;
        let bias = (self.version >= (3, 2, 1)) as u64;
        (i + p).checked_sub(bias)
    }

    /// Index of the keyframe that a frame with this granule position needs.
    pub fn granule_keyframe(&self, granulepos: i64) -> Option<u64> {
        let (i, _) = self.split_granule(granulepos)?;
        let bias = (self.version >= (3, 2, 1)) as u64;
        i.checked_sub(bias)
    }

    /// End time of a frame in seconds, as `theora_granule_time` (0x10021c90)
    /// reports it; rk_theora schedules frames with this value.
    pub fn granule_time(&self, granulepos: i64) -> Option<f64> {
        let f = self.granule_frame(granulepos)?;
        Some((f + 1) as f64 * self.frame_duration())
    }
}

/// The comment header.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comment {
    pub vendor: String,
    pub comments: Vec<String>,
}

/// The setup header, expanded into ready-to-use tables.
pub struct Setup {
    /// Loop filter limit per qi.
    pub(crate) lflims: [u8; 64],
    /// Dequantization matrices, `quant[qti][pli][qi][ci]` in natural order.
    pub(crate) quant: Box<[[[[u16; 64]; 64]; 3]; 2]>,
    pub(crate) huff: Vec<HuffTable>,
}

impl std::fmt::Debug for Setup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Setup").field("lflims", &&self.lflims[..]).finish_non_exhaustive()
    }
}

impl Setup {
    /// Loop filter limit used for frames whose first qi is `qi`.
    pub fn loop_filter_limit(&self, qi: usize) -> u8 {
        self.lflims[qi]
    }

    /// Dequantization factor for coefficient `ci` (natural order).
    pub fn quant(&self, inter: bool, plane: usize, qi: usize, ci: usize) -> u16 {
        self.quant[inter as usize][plane][qi][ci]
    }
}

fn check_header(p: &[u8], kind: u8, what: &'static str) -> Result<(), TheoraError> {
    if p.len() < 7 || p[0] != kind || &p[1..7] != b"theora" {
        return Err(TheoraError::NotHeader(what));
    }
    Ok(())
}

/// True for any of the three Theora header packets.
pub fn is_header(p: &[u8]) -> bool {
    p.len() >= 7 && p[0] & 0x80 != 0 && &p[1..7] == b"theora"
}

/// Parses the identification header (first packet of the stream).
pub fn parse_info(p: &[u8]) -> Result<Info, TheoraError> {
    check_header(p, 0x80, "identification")?;
    if p.len() < 42 {
        return Err(TheoraError::BadHeader("identification header too short"));
    }
    let mut br = BitReader::new(&p[7..]);
    let version = (br.read(8) as u8, br.read(8) as u8, br.read(8) as u8);
    // libtheora 1.0 takes any 3.2.x; earlier alphas used other header layouts.
    if version.0 != 3 || version.1 != 2 {
        return Err(TheoraError::Version(version.0, version.1, version.2));
    }
    let fmbw = br.read(16);
    let fmbh = br.read(16);
    let pic_width = br.read(24);
    let pic_height = br.read(24);
    let pic_x = br.read(8);
    let pic_y = br.read(8);
    let fps_num = br.read(32);
    let fps_den = br.read(32);
    let aspect_num = br.read(24);
    let aspect_den = br.read(24);
    let colorspace = br.read(8) as u8;
    let nominal_bitrate = br.read(24);
    let quality = br.read(6) as u8;
    let keyframe_granule_shift = br.read(5) as u8;
    let pixel_format = match br.read(2) {
        0 => PixelFormat::Yuv420,
        2 => PixelFormat::Yuv422,
        3 => PixelFormat::Yuv444,
        _ => return Err(TheoraError::BadHeader("reserved pixel format")),
    };
    let frame_width = fmbw * 16;
    let frame_height = fmbh * 16;
    if fmbw == 0 || fmbh == 0 {
        return Err(TheoraError::BadHeader("empty frame"));
    }
    if pic_x + pic_width > frame_width || pic_y + pic_height > frame_height {
        return Err(TheoraError::BadHeader("picture region outside the frame"));
    }
    if fps_num == 0 || fps_den == 0 {
        return Err(TheoraError::BadHeader("zero frame rate"));
    }
    Ok(Info {
        version,
        frame_width,
        frame_height,
        pic_width,
        pic_height,
        pic_x,
        pic_y,
        fps_num,
        fps_den,
        aspect_num,
        aspect_den,
        colorspace,
        nominal_bitrate,
        quality,
        keyframe_granule_shift,
        pixel_format,
    })
}

/// Parses the comment header (lengths are little-endian, as in Vorbis).
pub fn parse_comment(p: &[u8]) -> Result<Comment, TheoraError> {
    check_header(p, 0x81, "comment")?;
    let mut pos = 7;
    let mut take = |n: usize| -> Result<&[u8], TheoraError> {
        let s = p.get(pos..pos + n).ok_or(TheoraError::BadHeader("comment header truncated"))?;
        pos += n;
        Ok(s)
    };
    let le32 = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap()) as usize;
    let vlen = le32(take(4)?);
    let vendor = String::from_utf8_lossy(take(vlen)?).into_owned();
    let n = le32(take(4)?);
    let mut comments = Vec::new();
    for _ in 0..n {
        let len = le32(take(4)?);
        comments.push(String::from_utf8_lossy(take(len)?).into_owned());
    }
    Ok(Comment { vendor, comments })
}

/// Parses the setup header: loop filter limits, quantizer parameters and the
/// 80 token Huffman tables.
pub fn parse_setup(p: &[u8]) -> Result<Setup, TheoraError> {
    check_header(p, 0x82, "setup")?;
    let mut br = BitReader::new(&p[7..]);
    let bad = TheoraError::BadHeader;

    let mut lflims = [0u8; 64];
    let nbits = br.read(3);
    for l in lflims.iter_mut() {
        *l = br.read(nbits) as u8;
    }

    let nbits = br.read(4) + 1;
    let mut acscale = [0u16; 64];
    for s in acscale.iter_mut() {
        *s = br.read(nbits) as u16;
    }
    let nbits = br.read(4) + 1;
    let mut dcscale = [0u16; 64];
    for s in dcscale.iter_mut() {
        *s = br.read(nbits) as u16;
    }
    let nbms = br.read(9) as usize + 1;
    if nbms > 384 {
        return Err(bad("more than 384 base matrices"));
    }
    let mut bms = vec![[0u8; 64]; nbms];
    for bm in bms.iter_mut() {
        for v in bm.iter_mut() {
            *v = br.read(8) as u8;
        }
    }

    // Quant ranges per (qti, pli): sizes and the base matrix at each end.
    #[derive(Clone, Default)]
    struct Ranges {
        sizes: Vec<u32>,
        bmis: Vec<usize>,
    }
    let mut ranges: [[Ranges; 3]; 2] = Default::default();
    let bmi_bits = ilog(nbms as u32 - 1);
    for qti in 0..2 {
        for pli in 0..3 {
            let newqr = if qti > 0 || pli > 0 { br.read(1) } else { 1 };
            if newqr == 0 {
                let rpqr = if qti > 0 { br.read(1) } else { 0 };
                let (qtj, plj) = if rpqr == 1 { (qti - 1, pli) } else { ((3 * qti + pli - 1) / 3, (pli + 2) % 3) };
                ranges[qti][pli] = ranges[qtj][plj].clone();
            } else {
                let mut r = Ranges::default();
                let mut qi = 0u32;
                let bmi = br.read(bmi_bits) as usize;
                if bmi >= nbms {
                    return Err(bad("base matrix index out of range"));
                }
                r.bmis.push(bmi);
                while qi < 63 {
                    let size = br.read(ilog(62 - qi)) + 1;
                    qi += size;
                    r.sizes.push(size);
                    let bmi = br.read(bmi_bits) as usize;
                    if bmi >= nbms {
                        return Err(bad("base matrix index out of range"));
                    }
                    r.bmis.push(bmi);
                }
                if qi > 63 {
                    return Err(bad("quant ranges past qi 63"));
                }
                ranges[qti][pli] = r;
            }
        }
    }
    if br.overrun() {
        return Err(bad("setup header truncated"));
    }

    // Dequantization matrices for every qi (spec 6.4.3; libtheora 1.0
    // oc_dequant_tables_init does the same arithmetic).
    let mut quant: Box<[[[[u16; 64]; 64]; 3]; 2]> = Box::new([[[[0; 64]; 64]; 3]; 2]);
    for qti in 0..2 {
        for pli in 0..3 {
            let r = &ranges[qti][pli];
            for qi in 0..64u32 {
                // First range whose end reaches qi.
                let mut start = 0u32;
                let mut qri = 0;
                while qri + 1 < r.sizes.len() && qi > start + r.sizes[qri] {
                    start += r.sizes[qri];
                    qri += 1;
                }
                let size = r.sizes[qri];
                let end = start + size;
                let (b0, b1) = (&bms[r.bmis[qri]], &bms[r.bmis[qri + 1]]);
                for ci in 0..64 {
                    let bm = (2 * (end - qi) * b0[ci] as u32 + 2 * (qi - start) * b1[ci] as u32 + size) / (2 * size);
                    let (qmin, scale) = if ci == 0 {
                        (if qti == 0 { 16 } else { 32 }, dcscale[qi as usize] as u32)
                    } else {
                        (if qti == 0 { 8 } else { 16 }, acscale[qi as usize] as u32)
                    };
                    let q = (scale * bm / 100 * 4).clamp(qmin, 4096);
                    quant[qti][pli][qi as usize][ci] = q as u16;
                }
            }
        }
    }

    let mut huff = Vec::with_capacity(80);
    for _ in 0..80 {
        huff.push(HuffTable::read(&mut br).map_err(bad)?);
    }
    Ok(Setup { lflims, quant, huff })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn granule_helpers() {
        let mut info = Info {
            version: (3, 2, 1),
            frame_width: 64,
            frame_height: 48,
            pic_width: 60,
            pic_height: 40,
            pic_x: 0,
            pic_y: 8,
            fps_num: 25,
            fps_den: 1,
            aspect_num: 0,
            aspect_den: 0,
            colorspace: 0,
            nominal_bitrate: 0,
            quality: 0,
            keyframe_granule_shift: 6,
            pixel_format: PixelFormat::Yuv420,
        };
        // Frame 0 of a 3.2.1 stream is a keyframe with granule 1 << 6.
        assert_eq!(info.granule_frame(1 << 6), Some(0));
        assert_eq!(info.granule_frame((65 << 6) + 3), Some(67));
        assert_eq!(info.granule_keyframe((65 << 6) + 3), Some(64));
        assert_eq!(info.granule_time(1 << 6), Some(0.04));
        assert_eq!(info.pic_top(), 0);
        info.version = (3, 2, 0);
        assert_eq!(info.granule_frame(0), Some(0));
    }
}
