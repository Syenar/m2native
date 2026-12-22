//! Theora frame decoding (spec chapter 7), matched to libtheora 1.0 as built
//! into rk_theora.dll.

use super::idct::{dc_only, idct8x8};
use super::{Info, PixelFormat, Setup, TheoraError};
use crate::bits::BitReader;
use crate::frame::YuvFrame;

const INTER_NOMV: u8 = 0;
const INTRA: u8 = 1;
const INTER_MV: u8 = 2;
const INTER_MV_LAST: u8 = 3;
const INTER_MV_LAST2: u8 = 4;
const GOLDEN_MV: u8 = 6;
const INTER_MV_FOUR: u8 = 7;

/// Reference frame of each mode for DC prediction and motion compensation:
/// 0 none (intra), 1 previous frame, 2 golden frame.
const MODE_REF: [u8; 8] = [1, 0, 1, 1, 1, 2, 2, 1];

/// Mode alphabets of schemes 1..=6 (spec table 7.19; rk_theora 0x10041888).
const MODE_ALPHABETS: [[u8; 8]; 6] = [
    [3, 4, 2, 0, 1, 5, 6, 7],
    [3, 4, 0, 2, 1, 5, 6, 7],
    [3, 2, 4, 0, 1, 5, 6, 7],
    [3, 2, 0, 4, 1, 5, 6, 7],
    [0, 3, 4, 2, 1, 5, 6, 7],
    [0, 5, 3, 4, 2, 1, 6, 7],
];

/// Zig-zag index to natural coefficient index (rk_theora 0x10041338).
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56,
    57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Block order inside a superblock (Hilbert curve), (x, y) with y up.
const SB_BLOCKS: [(usize, usize); 16] = [
    (0, 0),
    (1, 0),
    (1, 1),
    (0, 1),
    (0, 2),
    (0, 3),
    (1, 3),
    (1, 2),
    (2, 2),
    (2, 3),
    (3, 3),
    (3, 2),
    (3, 1),
    (2, 1),
    (2, 0),
    (3, 0),
];

/// Macroblock order inside a luma superblock.
const SB_MBS: [(usize, usize); 4] = [(0, 0), (0, 1), (1, 1), (1, 0)];

/// Edge pixels kept around every reference plane; motion vectors reach at
/// most 16 pixels past the frame edge.
const BORDER: usize = 16;

/// What a data packet held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    /// An intra frame; it also becomes the golden frame.
    Key,
    Inter,
    /// A zero-byte packet: the previous frame is shown again.
    Duplicate,
}

#[derive(Debug, Clone)]
struct Plane {
    /// Size in blocks.
    nbw: usize,
    nbh: usize,
    /// First fragment of the plane in the frame-wide fragment numbering.
    foff: usize,
    width: usize,
    height: usize,
    stride: usize,
    /// Offset of pixel (0, 0) (bottom-left) in the plane buffer.
    origin: usize,
    len: usize,
    /// Motion vector precision bits: 1 for half-pel, 2 for quarter-pel.
    xprec: u32,
    yprec: u32,
}

#[derive(Debug, Clone)]
struct Mb {
    /// Luma fragments in raster order: bottom-left, bottom-right, top-left, top-right.
    luma: [u32; 4],
    /// Chroma fragments of one plane in raster order; the Cr plane uses the
    /// same positions offset by the plane size.
    chroma: [u32; 4],
    nchroma: u8,
}

#[derive(Default, Clone)]
struct FrameBuf {
    planes: [Vec<u8>; 3],
}

/// A Theora decoder for one stream.
pub struct Decoder {
    info: Info,
    setup: Setup,
    planes: [Plane; 3],
    nfrags: usize,
    /// All fragments in coded order (superblocks of Y, Cb, Cr; Hilbert order inside).
    coded_order: Vec<u32>,
    /// Superblocks as ranges of `coded_order`.
    sbs: Vec<(u32, u8)>,
    mbs: Vec<Mb>,
    /// Fragment to (plane, bx, by).
    frag_pos: Vec<(u8, u16, u16)>,

    bufs: [FrameBuf; 3],
    golden: Option<usize>,
    prev: Option<usize>,
    /// Buffer holding the frame to show (last decoded).
    shown: Option<usize>,
    frames: u64,

    // Per-frame state.
    coded: Vec<bool>,
    fmode: Vec<u8>,
    fmv: Vec<[i8; 2]>,
    dc: Vec<i16>,
    coded_list: Vec<u32>,
    coded_index: Vec<u32>,
    qii: Vec<u8>,
    coeffs: Vec<[i16; 64]>,
    tis: Vec<u8>,
    last_zzi: Vec<u8>,
    active: Vec<u32>,
    next_active: Vec<u32>,
    sb_state: Vec<u8>,
}

impl std::fmt::Debug for Decoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Decoder").field("info", &self.info).field("frames", &self.frames).finish_non_exhaustive()
    }
}

/// Long-run bit strings (spec 7.2.1): superblock flags and block qi indices.
struct LongRuns {
    bit: bool,
    left: u32,
    full: bool,
    started: bool,
}

impl LongRuns {
    fn new() -> Self {
        LongRuns { bit: false, left: 0, full: false, started: false }
    }

    #[inline]
    fn next(&mut self, br: &mut BitReader) -> bool {
        if self.left == 0 {
            if !self.started || self.full {
                self.bit = br.bit();
                self.started = true;
            } else {
                self.bit = !self.bit;
            }
            let len = long_run_len(br);
            self.full = len == 4129;
            self.left = len;
        }
        self.left -= 1;
        self.bit
    }
}

#[inline]
fn long_run_len(br: &mut BitReader) -> u32 {
    if !br.bit() {
        return 1;
    }
    if !br.bit() {
        return 2 + br.read(1);
    }
    if !br.bit() {
        return 4 + br.read(1);
    }
    if !br.bit() {
        return 6 + br.read(2);
    }
    if !br.bit() {
        return 10 + br.read(3);
    }
    if !br.bit() {
        return 18 + br.read(4);
    }
    34 + br.read(12)
}

/// Short-run bit strings (spec 7.2.2): per-block coded flags.
struct ShortRuns {
    bit: bool,
    left: u32,
    started: bool,
}

impl ShortRuns {
    fn new() -> Self {
        ShortRuns { bit: false, left: 0, started: false }
    }

    #[inline]
    fn next(&mut self, br: &mut BitReader) -> bool {
        if self.left == 0 {
            if self.started {
                self.bit = !self.bit;
            } else {
                self.bit = br.bit();
                self.started = true;
            }
            self.left = short_run_len(br);
        }
        self.left -= 1;
        self.bit
    }
}

#[inline]
fn short_run_len(br: &mut BitReader) -> u32 {
    if !br.bit() {
        return 1 + br.read(1);
    }
    if !br.bit() {
        return 3 + br.read(1);
    }
    if !br.bit() {
        return 5 + br.read(1);
    }
    if !br.bit() {
        return 7 + br.read(2);
    }
    if !br.bit() {
        return 11 + br.read(2);
    }
    15 + br.read(4)
}

/// One motion vector component (spec 7.5.1; libtheora `oc_vlc_mv_comp_unpack`
/// and `oc_clc_mv_comp_unpack`).
#[inline]
fn mv_comp(br: &mut BitReader, fixed: bool) -> i8 {
    if fixed {
        let v = br.read(6);
        let m = (v >> 1) as i8;
        return if v & 1 != 0 { -m } else { m };
    }
    let bits = br.read(3);
    let (mag, sign) = match bits {
        0 => return 0,
        1 => return 1,
        2 => return -1,
        3 | 4 => (bits as i8 - 1, br.read(1)),
        _ => {
            let b = br.read(bits - 2);
            ((1i8 << (bits - 3)) + (b >> 1) as i8, b & 1)
        }
    };
    if sign != 0 {
        -mag
    } else {
        mag
    }
}

/// Divide by 2^shift rounding half away from zero, as libtheora's
/// `OC_DIV_ROUND_POW2` (0x1002aa80 for 4:2:0).
#[inline]
fn div_round(v: i32, shift: u32) -> i8 {
    ((v + (v >> 31) + (1 << (shift - 1))) >> shift) as i8
}

#[inline(always)]
fn clamp255(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

impl Decoder {
    pub fn new(info: Info, setup: Setup) -> Decoder {
        let (xd, yd) = info.pixel_format.chroma_shift();
        let fmbw = (info.frame_width / 16) as usize;
        let fmbh = (info.frame_height / 16) as usize;
        let mk = |nbw: usize, nbh: usize, foff: usize, chroma: bool| {
            let width = nbw * 8;
            let height = nbh * 8;
            let stride = width + 2 * BORDER;
            Plane {
                nbw,
                nbh,
                foff,
                width,
                height,
                stride,
                origin: BORDER * stride + BORDER,
                len: stride * (height + 2 * BORDER),
                xprec: 1 + (chroma && xd == 1) as u32,
                yprec: 1 + (chroma && yd == 1) as u32,
            }
        };
        let y = mk(fmbw * 2, fmbh * 2, 0, false);
        let cw = (fmbw * 2) >> xd;
        let ch = (fmbh * 2) >> yd;
        let cb = mk(cw, ch, y.nbw * y.nbh, true);
        let cr = mk(cw, ch, cb.foff + cw * ch, true);
        let nfrags = cr.foff + cw * ch;
        let planes = [y, cb, cr];

        let mut frag_pos = vec![(0u8, 0u16, 0u16); nfrags];
        for (pli, p) in planes.iter().enumerate() {
            for by in 0..p.nbh {
                for bx in 0..p.nbw {
                    frag_pos[p.foff + by * p.nbw + bx] = (pli as u8, bx as u16, by as u16);
                }
            }
        }

        let mut coded_order = Vec::with_capacity(nfrags);
        let mut sbs = Vec::new();
        for p in &planes {
            for sby in 0..p.nbh.div_ceil(4) {
                for sbx in 0..p.nbw.div_ceil(4) {
                    let start = coded_order.len();
                    for &(dx, dy) in &SB_BLOCKS {
                        let (bx, by) = (sbx * 4 + dx, sby * 4 + dy);
                        if bx < p.nbw && by < p.nbh {
                            coded_order.push((p.foff + by * p.nbw + bx) as u32);
                        }
                    }
                    sbs.push((start as u32, (coded_order.len() - start) as u8));
                }
            }
        }

        let mut mbs = Vec::with_capacity(fmbw * fmbh);
        let (py, pc) = (&planes[0], &planes[1]);
        for sby in 0..py.nbh.div_ceil(4) {
            for sbx in 0..py.nbw.div_ceil(4) {
                for &(mx, my) in &SB_MBS {
                    let (mbx, mby) = (sbx * 2 + mx, sby * 2 + my);
                    if mbx >= fmbw || mby >= fmbh {
                        continue;
                    }
                    let l = |x: usize, y: usize| (py.foff + y * py.nbw + x) as u32;
                    let c = |x: usize, y: usize| (pc.foff + y * pc.nbw + x) as u32;
                    let luma = [l(2 * mbx, 2 * mby), l(2 * mbx + 1, 2 * mby), l(2 * mbx, 2 * mby + 1), l(2 * mbx + 1, 2 * mby + 1)];
                    let (chroma, nchroma) = match info.pixel_format {
                        PixelFormat::Yuv420 => ([c(mbx, mby), 0, 0, 0], 1),
                        PixelFormat::Yuv422 => ([c(mbx, 2 * mby), c(mbx, 2 * mby + 1), 0, 0], 2),
                        PixelFormat::Yuv444 => {
                            ([c(2 * mbx, 2 * mby), c(2 * mbx + 1, 2 * mby), c(2 * mbx, 2 * mby + 1), c(2 * mbx + 1, 2 * mby + 1)], 4)
                        }
                    };
                    mbs.push(Mb { luma, chroma, nchroma });
                }
            }
        }

        let nsbs = sbs.len();
        Decoder {
            info,
            setup,
            planes,
            nfrags,
            coded_order,
            sbs,
            mbs,
            frag_pos,
            bufs: Default::default(),
            golden: None,
            prev: None,
            shown: None,
            frames: 0,
            coded: vec![false; nfrags],
            fmode: vec![INTRA; nfrags],
            fmv: vec![[0; 2]; nfrags],
            dc: vec![0; nfrags],
            coded_list: Vec::with_capacity(nfrags),
            coded_index: vec![u32::MAX; nfrags],
            qii: Vec::new(),
            coeffs: Vec::new(),
            tis: Vec::new(),
            last_zzi: Vec::new(),
            active: Vec::new(),
            next_active: Vec::new(),
            sb_state: vec![0; nsbs],
        }
    }

    pub fn info(&self) -> &Info {
        &self.info
    }

    /// Data packets decoded so far, duplicates included.
    pub fn frames_decoded(&self) -> u64 {
        self.frames
    }

    /// True once a frame is available.
    pub fn has_frame(&self) -> bool {
        self.shown.is_some()
    }

    /// Forgets the reference frames, as after a seek: the next frame should be a keyframe.
    pub fn reset(&mut self) {
        self.golden = None;
        self.prev = None;
        self.shown = None;
    }

    fn alloc(&mut self, i: usize) {
        if self.bufs[i].planes[0].is_empty() {
            for (pli, p) in self.planes.iter().enumerate() {
                self.bufs[i].planes[pli] = vec![128; p.len];
            }
        }
    }

    /// Decodes one data packet.
    pub fn decode(&mut self, packet: &[u8]) -> Result<FrameKind, TheoraError> {
        if packet.is_empty() {
            // th_decode_packetin: an empty packet repeats the last frame.
            self.frames += 1;
            return Ok(FrameKind::Duplicate);
        }
        let mut br = BitReader::new(packet);
        if br.bit() {
            return Err(TheoraError::HeaderPacket);
        }
        let inter = br.bit();
        let mut qis = [br.read(6) as usize, 0, 0];
        let mut nqis = 1;
        if br.bit() {
            qis[1] = br.read(6) as usize;
            nqis = 2;
            if br.bit() {
                qis[2] = br.read(6) as usize;
                nqis = 3;
            }
        }
        if !inter && br.read(3) != 0 {
            // libtheora returns TH_EIMPL and leaves the frame alone.
            return Err(TheoraError::BadFrame("reserved keyframe bits set"));
        }
        if inter && (self.golden.is_none() || self.prev.is_none()) {
            // Decoding did not start on a keyframe: libtheora fills the
            // references with mid gray.
            self.alloc(0);
            for b in self.bufs[0].planes.iter_mut() {
                b.fill(128);
            }
            self.golden = Some(0);
            self.prev = Some(0);
        }
        let cur = (0..3).find(|&i| Some(i) != self.golden && Some(i) != self.prev).unwrap();
        self.alloc(cur);

        if inter {
            self.read_coded_flags(&mut br);
            self.read_modes(&mut br);
            self.read_mvs(&mut br);
        } else {
            self.coded.fill(true);
            self.coded_list.clear();
            self.coded_list.extend_from_slice(&self.coded_order);
            self.fmode.fill(INTRA);
        }
        for (ci, &fi) in self.coded_list.iter().enumerate() {
            self.coded_index[fi as usize] = ci as u32;
        }
        self.read_qiis(&mut br, nqis);
        self.read_tokens(&mut br);
        self.predict_dc();

        let mut out = std::mem::take(&mut self.bufs[cur]);
        {
            let prev = self.prev.map(|i| &self.bufs[i]);
            let golden = self.golden.map(|i| &self.bufs[i]);
            self.reconstruct(&mut out, prev, golden, &qis);
            let limit = self.setup.lflims[qis[0]] as i32;
            if limit != 0 {
                self.loop_filter(&mut out, limit);
            }
            self.fill_borders(&mut out);
        }
        self.bufs[cur] = out;
        for &fi in &self.coded_list {
            self.coded_index[fi as usize] = u32::MAX;
        }

        if !inter {
            self.golden = Some(cur);
        }
        self.prev = Some(cur);
        self.shown = Some(cur);
        self.frames += 1;
        Ok(if inter { FrameKind::Inter } else { FrameKind::Key })
    }

    /// Spec 7.3: superblock and block coded flags (inter frames).
    fn read_coded_flags(&mut self, br: &mut BitReader) {
        let nsbs = self.sbs.len();
        // 0 not coded, 1 partially, 2 fully.
        let mut runs = LongRuns::new();
        let mut npartial = 0;
        for s in self.sb_state.iter_mut() {
            let p = runs.next(br);
            *s = p as u8;
            npartial += p as usize;
        }
        if npartial < nsbs {
            let mut runs = LongRuns::new();
            for s in self.sb_state.iter_mut() {
                if *s == 0 && runs.next(br) {
                    *s = 2;
                }
            }
        }
        let mut runs = ShortRuns::new();
        self.coded_list.clear();
        for (si, &(start, n)) in self.sbs.iter().enumerate() {
            let state = self.sb_state[si];
            for &fi in &self.coded_order[start as usize..start as usize + n as usize] {
                let c = match state {
                    0 => false,
                    2 => true,
                    _ => runs.next(br),
                };
                self.coded[fi as usize] = c;
                if c {
                    self.coded_list.push(fi);
                }
            }
        }
    }

    /// Spec 7.4: macroblock modes (inter frames).
    fn read_modes(&mut self, br: &mut BitReader) {
        let scheme = br.read(3) as usize;
        let mut alphabet = [0u8; 8];
        match scheme {
            0 => {
                for mi in 0..8u8 {
                    alphabet[br.read(3) as usize] = mi;
                }
            }
            1..=6 => alphabet = MODE_ALPHABETS[scheme - 1],
            _ => alphabet = [0, 1, 2, 3, 4, 5, 6, 7],
        }
        for mb in &self.mbs {
            let any_luma = mb.luma.iter().any(|&f| self.coded[f as usize]);
            let mode = if !any_luma {
                INTER_NOMV
            } else if scheme == 7 {
                br.read(3) as u8
            } else {
                let mut i = 0;
                while i < 7 && br.bit() {
                    i += 1;
                }
                alphabet[i]
            };
            for &f in &mb.luma {
                self.fmode[f as usize] = mode;
            }
            let cr_off = self.planes[2].foff - self.planes[1].foff;
            for &f in &mb.chroma[..mb.nchroma as usize] {
                self.fmode[f as usize] = mode;
                self.fmode[f as usize + cr_off] = mode;
            }
        }
    }

    /// Spec 7.5: motion vectors (inter frames).
    fn read_mvs(&mut self, br: &mut BitReader) {
        let fixed = br.bit();
        let mut last1 = [0i8; 2];
        let mut last2 = [0i8; 2];
        let cr_off = self.planes[2].foff - self.planes[1].foff;
        for mb in &self.mbs {
            let nc = mb.nchroma as usize;
            let any = mb.luma.iter().any(|&f| self.coded[f as usize])
                || mb.chroma[..nc].iter().any(|&f| self.coded[f as usize] || self.coded[f as usize + cr_off]);
            if !any {
                continue;
            }
            let mode = self.fmode[mb.luma[0] as usize];
            let mv = match mode {
                INTER_MV_FOUR => {
                    let mut l = [[0i8; 2]; 4];
                    let mut last = None;
                    for (bi, &f) in mb.luma.iter().enumerate() {
                        if self.coded[f as usize] {
                            l[bi] = [mv_comp(br, fixed), mv_comp(br, fixed)];
                            self.fmv[f as usize] = l[bi];
                            last = Some(l[bi]);
                        }
                    }
                    if let Some(v) = last {
                        last2 = last1;
                        last1 = v;
                    }
                    let sum = |a: &[usize]| -> [i32; 2] {
                        let mut s = [0i32; 2];
                        for &i in a {
                            s[0] += l[i][0] as i32;
                            s[1] += l[i][1] as i32;
                        }
                        s
                    };
                    let cmv: [[i8; 2]; 4] = match self.info.pixel_format {
                        PixelFormat::Yuv420 => {
                            let s = sum(&[0, 1, 2, 3]);
                            [[div_round(s[0], 2), div_round(s[1], 2)], [0; 2], [0; 2], [0; 2]]
                        }
                        PixelFormat::Yuv422 => {
                            let (a, b) = (sum(&[0, 1]), sum(&[2, 3]));
                            [[div_round(a[0], 1), div_round(a[1], 1)], [div_round(b[0], 1), div_round(b[1], 1)], [0; 2], [0; 2]]
                        }
                        PixelFormat::Yuv444 => l,
                    };
                    for (ci, &f) in mb.chroma[..nc].iter().enumerate() {
                        self.fmv[f as usize] = cmv[ci];
                        self.fmv[f as usize + cr_off] = cmv[ci];
                    }
                    continue;
                }
                INTER_MV => {
                    let v = [mv_comp(br, fixed), mv_comp(br, fixed)];
                    last2 = last1;
                    last1 = v;
                    v
                }
                INTER_MV_LAST => last1,
                INTER_MV_LAST2 => {
                    let v = last2;
                    last2 = last1;
                    last1 = v;
                    v
                }
                GOLDEN_MV => [mv_comp(br, fixed), mv_comp(br, fixed)],
                _ => [0, 0],
            };
            for &f in &mb.luma {
                self.fmv[f as usize] = mv;
            }
            for &f in &mb.chroma[..nc] {
                self.fmv[f as usize] = mv;
                self.fmv[f as usize + cr_off] = mv;
            }
        }
    }

    /// Spec 7.6: per-block qi indices.
    fn read_qiis(&mut self, br: &mut BitReader, nqis: usize) {
        let n = self.coded_list.len();
        self.qii.clear();
        self.qii.resize(n, 0);
        if nqis == 1 || n == 0 {
            return;
        }
        let mut runs = LongRuns::new();
        for q in self.qii.iter_mut() {
            *q = runs.next(br) as u8;
        }
        if nqis == 3 && self.qii.iter().any(|&q| q != 0) {
            let mut runs = LongRuns::new();
            for q in self.qii.iter_mut() {
                if *q != 0 {
                    *q += runs.next(br) as u8;
                }
            }
        }
    }

    /// Spec 7.7: DCT tokens, level by level over the coded blocks.
    fn read_tokens(&mut self, br: &mut BitReader) {
        let n = self.coded_list.len();
        self.coeffs.clear();
        self.coeffs.resize(n, [0; 64]);
        self.tis.clear();
        self.tis.resize(n, 0);
        self.last_zzi.clear();
        self.last_zzi.resize(n, 0);
        let nluma = self.coded_list.iter().take_while(|&&f| (f as usize) < self.planes[1].foff).count();
        let mut active = std::mem::take(&mut self.active);
        let mut next = std::mem::take(&mut self.next_active);
        active.clear();
        active.extend(0..n as u32);
        let mut eobs: u32 = 0;
        let (mut htil, mut htic) = (0usize, 0usize);
        for ti in 0..64usize {
            if ti <= 1 {
                htil = br.read(4) as usize;
                htic = br.read(4) as usize;
            }
            if active.is_empty() {
                break;
            }
            let hg = match ti {
                0 => 0,
                1..=5 => 1,
                6..=14 => 2,
                15..=27 => 3,
                _ => 4,
            };
            let tl = &self.setup.huff[hg * 16 + htil];
            let tc = &self.setup.huff[hg * 16 + htic];
            next.clear();
            for &c in &active {
                let c = c as usize;
                if self.tis[c] as usize != ti {
                    next.push(c as u32);
                    continue;
                }
                self.last_zzi[c] = ti as u8;
                if eobs > 0 {
                    eobs -= 1;
                    self.tis[c] = 64;
                    continue;
                }
                let token = if c < nluma { tl.decode(br) } else { tc.decode(br) };
                if token < 7 {
                    eobs = match token {
                        0 => 1,
                        1 => 2,
                        2 => 3,
                        3 => 4 + br.read(2),
                        4 => 8 + br.read(3),
                        5 => 16 + br.read(4),
                        _ => match br.read(12) {
                            // Zero: every block left in the frame.
                            0 => u32::MAX,
                            v => v,
                        },
                    };
                    eobs -= 1;
                    self.tis[c] = 64;
                    continue;
                }
                let coef = &mut self.coeffs[c];
                let mut t = ti;
                let (run, val): (usize, i32) = match token {
                    7 => (br.read(3) as usize + 1, 0),
                    8 => (br.read(6) as usize + 1, 0),
                    9 => (0, 1),
                    10 => (0, -1),
                    11 => (0, 2),
                    12 => (0, -2),
                    13..=16 => {
                        let v = token as i32 - 10;
                        (0, if br.bit() { -v } else { v })
                    }
                    17..=22 => {
                        let (base, bits) = [(7, 1), (9, 2), (13, 3), (21, 4), (37, 5), (69, 9)][token as usize - 17];
                        let neg = br.bit();
                        let v = base + br.read(bits) as i32;
                        (0, if neg { -v } else { v })
                    }
                    23..=27 => {
                        let neg = br.bit();
                        (token as usize - 22, if neg { -1 } else { 1 })
                    }
                    28 => {
                        let neg = br.bit();
                        (6 + br.read(2) as usize, if neg { -1 } else { 1 })
                    }
                    29 => {
                        let neg = br.bit();
                        (10 + br.read(3) as usize, if neg { -1 } else { 1 })
                    }
                    30 => {
                        let neg = br.bit();
                        let v = 2 + br.read(1) as i32;
                        (1, if neg { -v } else { v })
                    }
                    _ => {
                        let neg = br.bit();
                        let v = 2 + br.read(1) as i32;
                        (2 + br.read(1) as usize, if neg { -v } else { v })
                    }
                };
                if token <= 8 {
                    t += run;
                } else {
                    t += run;
                    if t < 64 {
                        coef[t] = val as i16;
                    }
                    t += 1;
                }
                let t = t.min(64);
                self.tis[c] = t as u8;
                if t < 64 {
                    next.push(c as u32);
                }
            }
            std::mem::swap(&mut active, &mut next);
        }
        self.active = active;
        self.next_active = next;
    }

    /// Spec 7.8: undo DC prediction, plane by plane in raster order.
    fn predict_dc(&mut self) {
        for p in &self.planes {
            let mut last = [0i32; 3];
            for by in 0..p.nbh {
                for bx in 0..p.nbw {
                    let fi = p.foff + by * p.nbw + bx;
                    if !self.coded[fi] {
                        continue;
                    }
                    let rf = MODE_REF[self.fmode[fi] as usize];
                    let usable = |f: usize| self.coded[f] && MODE_REF[self.fmode[f] as usize] == rf;
                    let (mut mask, mut vl, mut vul, mut vu, mut vur) = (0u32, 0i32, 0i32, 0i32, 0i32);
                    if bx > 0 && usable(fi - 1) {
                        mask |= 1;
                        vl = self.dc[fi - 1] as i32;
                    }
                    if by > 0 {
                        let d = fi - p.nbw;
                        if usable(d) {
                            mask |= 4;
                            vu = self.dc[d] as i32;
                        }
                        if bx > 0 && usable(d - 1) {
                            mask |= 8;
                            vul = self.dc[d - 1] as i32;
                        }
                        if bx + 1 < p.nbw && usable(d + 1) {
                            mask |= 2;
                            vur = self.dc[d + 1] as i32;
                        }
                    }
                    let pred = if mask == 0 {
                        last[rf as usize]
                    } else {
                        // Weights for (lower-left, below, lower-right, left), over 128.
                        const W: [[i32; 4]; 16] = [
                            [0, 0, 0, 0],
                            [0, 0, 0, 128],
                            [0, 0, 128, 0],
                            [0, 0, 53, 75],
                            [0, 128, 0, 0],
                            [0, 64, 0, 64],
                            [0, 128, 0, 0],
                            [0, 0, 53, 75],
                            [128, 0, 0, 0],
                            [0, 0, 0, 128],
                            [64, 0, 64, 0],
                            [0, 0, 53, 75],
                            [0, 128, 0, 0],
                            [-104, 116, 0, 116],
                            [24, 80, 24, 0],
                            [-104, 116, 0, 116],
                        ];
                        let w = W[mask as usize];
                        let mut pr = (w[0] * vul + w[1] * vu + w[2] * vur + w[3] * vl) / 128;
                        if mask & 13 == 13 {
                            if (pr - vu).abs() > 128 {
                                pr = vu;
                            } else if (pr - vl).abs() > 128 {
                                pr = vl;
                            } else if (pr - vul).abs() > 128 {
                                pr = vul;
                            }
                        }
                        pr
                    };
                    let ci = self.coded_index[fi] as usize;
                    let v = (self.coeffs[ci][0] as i32 + pred) as i16;
                    self.dc[fi] = v;
                    last[rf as usize] = v as i32;
                }
            }
        }
    }

    /// Spec 7.9: dequantize, inverse transform and add to the prediction
    /// (0x1002fd60); blocks that are not coded are copied from the previous frame.
    fn reconstruct(&self, out: &mut FrameBuf, prev: Option<&FrameBuf>, golden: Option<&FrameBuf>, qis: &[usize; 3]) {
        let mut res = [0i16; 64];
        let mut dq = [0i16; 64];
        for fi in 0..self.nfrags {
            let (pli, bx, by) = self.frag_pos[fi];
            let p = &self.planes[pli as usize];
            let pos = p.origin + by as usize * 8 * p.stride + bx as usize * 8;
            let dst = &mut out.planes[pli as usize];
            if !self.coded[fi] {
                let src = &prev.expect("inter frame without reference").planes[pli as usize];
                for r in 0..8 {
                    let o = pos + r * p.stride;
                    dst[o..o + 8].copy_from_slice(&src[o..o + 8]);
                }
                continue;
            }
            let ci = self.coded_index[fi] as usize;
            let mode = self.fmode[fi];
            let inter = (mode != INTRA) as usize;
            let q = &self.setup.quant[inter][pli as usize];
            let dcq = q[qis[0]][0];
            if self.last_zzi[ci] < 2 {
                res = [dc_only(self.dc[fi], dcq); 64];
            } else {
                let acq = &q[qis[self.qii[ci] as usize]];
                let coef = &self.coeffs[ci];
                dq[0] = (self.dc[fi] as i32 * dcq as i32) as i16;
                for zzi in 1..64 {
                    let c = ZIGZAG[zzi] as usize;
                    dq[c] = (coef[zzi] as i32 * acq[c] as i32) as i16;
                }
                idct8x8(&dq, &mut res);
            }
            if mode == INTRA {
                for (r, rr) in res.chunks_exact(8).enumerate() {
                    let o = pos + r * p.stride;
                    for (d, &v) in dst[o..o + 8].iter_mut().zip(rr) {
                        *d = clamp255(v as i32 + 128);
                    }
                }
                continue;
            }
            let refbuf = if MODE_REF[mode as usize] == 2 { golden } else { prev };
            let src = &refbuf.expect("inter frame without reference").planes[pli as usize];
            let [mvx, mvy] = self.fmv[fi];
            let (mvx, mvy) = (mvx as isize, mvy as isize);
            let stride = p.stride as isize;
            // oc_state_get_mv_offsets (0x1002fc90).
            let xfrac = mvx & ((1 << p.xprec) - 1) != 0;
            let yfrac = mvy & ((1 << p.yprec) - 1) != 0;
            let off0 = (mvy >> p.yprec) * stride + (mvx >> p.xprec);
            let base = pos as isize;
            if xfrac || yfrac {
                let mut o = [off0, off0];
                if xfrac {
                    o[(mvx >= 0) as usize] += 1;
                }
                if yfrac {
                    o[(mvy >= 0) as usize] += stride;
                }
                for (r, rr) in res.chunks_exact(8).enumerate() {
                    let row = base + r as isize * stride;
                    let d = row as usize;
                    let (s0, s1) = ((row + o[0]) as usize, (row + o[1]) as usize);
                    let (a, b) = (&src[s0..s0 + 8], &src[s1..s1 + 8]);
                    for (c, dv) in dst[d..d + 8].iter_mut().enumerate() {
                        let pr = (a[c] as i32 + b[c] as i32) >> 1;
                        *dv = clamp255(pr + rr[c] as i32);
                    }
                }
            } else {
                for (r, rr) in res.chunks_exact(8).enumerate() {
                    let row = base + r as isize * stride;
                    let (d, s) = (row as usize, (row + off0) as usize);
                    for ((dv, &sv), &v) in dst[d..d + 8].iter_mut().zip(&src[s..s + 8]).zip(rr) {
                        *dv = clamp255(sv as i32 + v as i32);
                    }
                }
            }
        }
    }

    /// Spec 7.10 in libtheora's order: for each coded block in raster order its
    /// left and bottom edges, then its right and top edges when that neighbour
    /// is not coded (loop_filter_h at 0x100300a0, limits table at 0x100304c0).
    fn loop_filter(&self, out: &mut FrameBuf, limit: i32) {
        let mut bv = [0i32; 256];
        for i in 0..limit {
            if 127 - i - limit >= 0 {
                bv[(127 - i - limit) as usize] = i - limit;
            }
            bv[(127 - i) as usize] = -i;
            bv[(127 + i) as usize] = i;
            if 127 + i + limit < 256 {
                bv[(127 + i + limit) as usize] = limit - i;
            }
        }
        let f = |v: i32| bv[(((v + 4) >> 3) + 127) as usize];
        let filter_h = |buf: &mut [u8], pix: usize, stride: usize| {
            for r in 0..8 {
                let o = pix + r * stride - 2;
                let p = &mut buf[o..o + 4];
                let d = f(p[0] as i32 - p[3] as i32 + 3 * (p[2] as i32 - p[1] as i32));
                p[1] = clamp255(p[1] as i32 + d);
                p[2] = clamp255(p[2] as i32 - d);
            }
        };
        let filter_v = |buf: &mut [u8], pix: usize, stride: usize| {
            let o = pix - 2 * stride;
            for x in 0..8 {
                let (a, b, c, e) = (o + x, o + stride + x, o + 2 * stride + x, o + 3 * stride + x);
                let d = f(buf[a] as i32 - buf[e] as i32 + 3 * (buf[c] as i32 - buf[b] as i32));
                buf[b] = clamp255(buf[b] as i32 + d);
                buf[c] = clamp255(buf[c] as i32 - d);
            }
        };
        for (pli, p) in self.planes.iter().enumerate() {
            let buf = &mut out.planes[pli];
            for by in 0..p.nbh {
                for bx in 0..p.nbw {
                    let fi = p.foff + by * p.nbw + bx;
                    if !self.coded[fi] {
                        continue;
                    }
                    let pix = p.origin + by * 8 * p.stride + bx * 8;
                    if bx > 0 {
                        filter_h(buf, pix, p.stride);
                    }
                    if by > 0 {
                        filter_v(buf, pix, p.stride);
                    }
                    if bx + 1 < p.nbw && !self.coded[fi + 1] {
                        filter_h(buf, pix + 8, p.stride);
                    }
                    if by + 1 < p.nbh && !self.coded[fi + p.nbw] {
                        filter_v(buf, pix + 8 * p.stride, p.stride);
                    }
                }
            }
        }
    }

    /// Replicates the edge pixels into the borders for motion compensation.
    fn fill_borders(&self, out: &mut FrameBuf) {
        for (pli, p) in self.planes.iter().enumerate() {
            let buf = &mut out.planes[pli];
            for y in 0..p.height {
                let row = p.origin + y * p.stride;
                let (l, r) = (buf[row], buf[row + p.width - 1]);
                buf[row - BORDER..row].fill(l);
                buf[row + p.width..row + p.width + BORDER].fill(r);
            }
            let first = p.origin - BORDER;
            let last = first + (p.height - 1) * p.stride;
            for k in 1..=BORDER {
                buf.copy_within(first..first + p.stride, first - k * p.stride);
                buf.copy_within(last..last + p.stride, last + k * p.stride);
            }
        }
    }

    /// Copies the current frame out, rows top-down, the whole coded frame.
    pub fn frame(&self, out: &mut YuvFrame) -> bool {
        let Some(i) = self.shown else { return false };
        let (xd, yd) = self.info.pixel_format.chroma_shift();
        out.width = self.info.frame_width;
        out.height = self.info.frame_height;
        out.chroma_width = self.info.frame_width >> xd;
        out.chroma_height = self.info.frame_height >> yd;
        let dst = [&mut out.y, &mut out.cb, &mut out.cr];
        for (pli, d) in dst.into_iter().enumerate() {
            let p = &self.planes[pli];
            let src = &self.bufs[i].planes[pli];
            d.resize(p.width * p.height, 0);
            for y in 0..p.height {
                let s = p.origin + (p.height - 1 - y) * p.stride;
                d[y * p.width..(y + 1) * p.width].copy_from_slice(&src[s..s + p.width]);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mv_rounding_matches_libtheora() {
        // OC_DIV_ROUND_POW2: halves round away from zero.
        assert_eq!([div_round(2, 2), div_round(-2, 2), div_round(-1, 2), div_round(6, 2), div_round(-6, 2)], [1, -1, 0, 2, -2]);
        assert_eq!([div_round(1, 1), div_round(-1, 1), div_round(-3, 1)], [1, -1, -2]);
    }

    #[test]
    fn mv_codes() {
        // "000" 0, "001" 1, "010" -1, "0111" -2, "1001" -3, "101111" -7, "11111111" -31.
        let bits = "000".to_string() + "001" + "010" + "0111" + "1001" + "101111" + "11111111" + "1100000";
        let mut data = vec![0u8; 16];
        for (i, c) in bits.chars().enumerate() {
            if c == '1' {
                data[i / 8] |= 0x80 >> (i % 8);
            }
        }
        let mut br = BitReader::new(&data);
        let got: Vec<i8> = (0..8).map(|_| mv_comp(&mut br, false)).collect();
        assert_eq!(got, [0, 1, -1, -2, -3, -7, -31, 8]);
    }
}
