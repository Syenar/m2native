//! RIFF WAVE reading and writing.
//!
//! Every `.wav` in the install (1,477 distinct files over the four editions)
//! is format tag 1, 16-bit PCM, mono or stereo, at 44,100 Hz (three files at
//! 11,025 Hz). The reader also takes 8/24/32-bit PCM, IEEE float,
//! `WAVE_FORMAT_EXTENSIBLE`, IMA ADPCM (Miles' own compressed format) and
//! Microsoft ADPCM, so user content in those formats plays too.
//!
//! Chunk walking follows the RIFF rules: chunks are padded to an even size,
//! unknown chunks (`LIST`, `bext`, `DISP`, `_PMX`, `smpl`...) are skipped,
//! and a `data` chunk that claims more bytes than the file holds is cut at
//! the end of the file. A trailing partial frame is dropped.

use crate::sound::Sound;
use crate::AudioError;

pub const WAVE_FORMAT_PCM: u16 = 0x0001;
pub const WAVE_FORMAT_ADPCM: u16 = 0x0002;
pub const WAVE_FORMAT_IEEE_FLOAT: u16 = 0x0003;
pub const WAVE_FORMAT_IMA_ADPCM: u16 = 0x0011;
pub const WAVE_FORMAT_EXTENSIBLE: u16 = 0xfffe;

/// What the `fmt ` and `data` chunks say.
#[derive(Debug, Clone, PartialEq)]
pub struct WavInfo {
    /// Format tag, with `WAVE_FORMAT_EXTENSIBLE` resolved to its sub-format.
    pub format: u16,
    pub channels: u16,
    pub rate: u32,
    pub byte_rate: u32,
    pub block_align: u16,
    pub bits: u16,
    /// Offset and usable length of the sample data in the file.
    pub data_offset: usize,
    pub data_len: usize,
    /// Length the `data` chunk header declares (may exceed the file).
    pub declared_len: u32,
    /// Extra `fmt ` bytes after the 16-byte base (ADPCM coefficients...).
    pub extra: Vec<u8>,
    /// Chunk ids in file order.
    pub chunks: Vec<[u8; 4]>,
}

fn u16le(d: &[u8], p: usize) -> u16 {
    u16::from_le_bytes([d[p], d[p + 1]])
}
fn u32le(d: &[u8], p: usize) -> u32 {
    u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]])
}

/// Parse the RIFF structure without decoding samples.
pub fn parse(d: &[u8]) -> Result<WavInfo, AudioError> {
    let bad = |m: &str| AudioError::Format(format!("wav: {m}"));
    if d.len() < 12 || &d[0..4] != b"RIFF" || &d[8..12] != b"WAVE" {
        return Err(bad("not a RIFF WAVE file"));
    }
    let mut p = 12usize;
    let mut fmt: Option<(u16, u16, u32, u32, u16, u16, Vec<u8>)> = None;
    let mut data: Option<(usize, usize, u32)> = None;
    let mut chunks = Vec::new();
    while p + 8 <= d.len() {
        let id: [u8; 4] = d[p..p + 4].try_into().unwrap();
        let size = u32le(d, p + 4);
        let body = p + 8;
        let avail = d.len() - body;
        chunks.push(id);
        match &id {
            b"fmt " if fmt.is_none() => {
                if (size as usize) < 16 || avail < 16 {
                    return Err(bad("short fmt chunk"));
                }
                let n = (size as usize).min(avail);
                let mut tag = u16le(d, body);
                let channels = u16le(d, body + 2);
                let rate = u32le(d, body + 4);
                let byte_rate = u32le(d, body + 8);
                let align = u16le(d, body + 12);
                let bits = u16le(d, body + 14);
                let extra = if n > 18 {
                    let cb = (u16le(d, body + 16) as usize).min(n - 18);
                    d[body + 18..body + 18 + cb].to_vec()
                } else {
                    Vec::new()
                };
                if tag == WAVE_FORMAT_EXTENSIBLE {
                    if extra.len() < 22 {
                        return Err(bad("short WAVE_FORMAT_EXTENSIBLE"));
                    }
                    tag = u16le(&extra, 6);
                }
                fmt = Some((tag, channels, rate, byte_rate, align, bits, extra));
            }
            b"data" if data.is_none() => {
                let len = (size as usize).min(avail);
                data = Some((body, len, size));
            }
            _ => {}
        }
        // Chunks are word aligned; the last one may lack its pad byte.
        p = body.saturating_add(size as usize).saturating_add((size & 1) as usize);
    }
    let (format, channels, rate, byte_rate, block_align, bits, extra) = fmt.ok_or_else(|| bad("no fmt chunk"))?;
    let (data_offset, data_len, declared_len) = data.ok_or_else(|| bad("no data chunk"))?;
    if channels == 0 || rate == 0 {
        return Err(bad("zero channels or rate"));
    }
    Ok(WavInfo { format, channels, rate, byte_rate, block_align, bits, data_offset, data_len, declared_len, extra, chunks })
}

/// Decode a WAV file.
pub fn decode(d: &[u8]) -> Result<(WavInfo, Sound), AudioError> {
    let info = parse(d)?;
    let raw = &d[info.data_offset..info.data_offset + info.data_len];
    let ch = info.channels as usize;
    let unsupported = || AudioError::Unsupported(format!("wav format {:#x}, {} bits", info.format, info.bits));
    let sound = match (info.format, info.bits) {
        (WAVE_FORMAT_PCM, 8) => {
            let n = raw.len() / ch * ch;
            Sound::new_i16(info.rate, info.channels, raw[..n].iter().map(|&b| ((b as i16) - 128) << 8).collect())
        }
        (WAVE_FORMAT_PCM, 16) => {
            let n = raw.len() / (2 * ch) * ch;
            Sound::new_i16(info.rate, info.channels, (0..n).map(|i| i16::from_le_bytes([raw[2 * i], raw[2 * i + 1]])).collect())
        }
        (WAVE_FORMAT_PCM, 24) => {
            let n = raw.len() / (3 * ch) * ch;
            let v = (0..n)
                .map(|i| {
                    let s = i32::from_le_bytes([0, raw[3 * i], raw[3 * i + 1], raw[3 * i + 2]]);
                    s as f32 / 2147483648.0
                })
                .collect();
            Sound::new_f32(info.rate, info.channels, v)
        }
        (WAVE_FORMAT_PCM, 32) => {
            let n = raw.len() / (4 * ch) * ch;
            Sound::new_f32(info.rate, info.channels, (0..n).map(|i| u32le(raw, 4 * i) as i32 as f32 / 2147483648.0).collect())
        }
        (WAVE_FORMAT_IEEE_FLOAT, 32) => {
            let n = raw.len() / (4 * ch) * ch;
            Sound::new_f32(info.rate, info.channels, (0..n).map(|i| f32::from_bits(u32le(raw, 4 * i))).collect())
        }
        (WAVE_FORMAT_IEEE_FLOAT, 64) => {
            let n = raw.len() / (8 * ch) * ch;
            let v = (0..n).map(|i| f64::from_le_bytes(raw[8 * i..8 * i + 8].try_into().unwrap()) as f32).collect();
            Sound::new_f32(info.rate, info.channels, v)
        }
        (WAVE_FORMAT_IMA_ADPCM, 4) => Sound::new_i16(info.rate, info.channels, ima_adpcm(raw, ch, info.block_align as usize)?),
        (WAVE_FORMAT_ADPCM, 4) => Sound::new_i16(info.rate, info.channels, ms_adpcm(raw, ch, info.block_align as usize, &info.extra)?),
        _ => return Err(unsupported()),
    };
    Ok((info, sound))
}

const IMA_INDEX: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
const IMA_STEP: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107,
    118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
    1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894,
    6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];

/// IMA (DVI) ADPCM as stored in WAV: per block and channel a 4-byte header
/// (first sample, step index), then 4-byte groups of 8 nibbles per channel,
/// low nibble first.
fn ima_adpcm(raw: &[u8], ch: usize, align: usize) -> Result<Vec<i16>, AudioError> {
    if align < 4 * ch || (align - 4 * ch) % (4 * ch) != 0 {
        return Err(AudioError::Format(format!("ima adpcm: bad block align {align}")));
    }
    let per_block = (align - 4 * ch) * 2 / ch + 1;
    let mut out = Vec::with_capacity(raw.len() / align * per_block * ch);
    for block in raw.chunks_exact(align) {
        let mut pred = [0i32; 8];
        let mut idx = [0i32; 8];
        let base = out.len();
        out.resize(base + per_block * ch, 0);
        for c in 0..ch.min(8) {
            pred[c] = i16::from_le_bytes([block[4 * c], block[4 * c + 1]]) as i32;
            idx[c] = (block[4 * c + 2] as i32).clamp(0, 88);
            out[base + c] = pred[c] as i16;
        }
        let groups = (align - 4 * ch) / (4 * ch);
        for g in 0..groups {
            for c in 0..ch.min(8) {
                let bytes = &block[4 * ch + (g * ch + c) * 4..][..4];
                for (k, &b) in bytes.iter().enumerate() {
                    for (h, nib) in [b & 15, b >> 4].into_iter().enumerate() {
                        let step = IMA_STEP[idx[c] as usize];
                        let mut diff = step >> 3;
                        if nib & 4 != 0 { diff += step; }
                        if nib & 2 != 0 { diff += step >> 1; }
                        if nib & 1 != 0 { diff += step >> 2; }
                        pred[c] = if nib & 8 != 0 { pred[c] - diff } else { pred[c] + diff }.clamp(-32768, 32767);
                        idx[c] = (idx[c] + IMA_INDEX[nib as usize]).clamp(0, 88);
                        let n = 1 + g * 8 + k * 2 + h;
                        out[base + n * ch + c] = pred[c] as i16;
                    }
                }
            }
        }
    }
    Ok(out)
}

const MS_ADAPT: [i32; 16] = [230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230];
const MS_COEF: [(i32, i32); 7] = [(256, 0), (512, -256), (0, 0), (192, 64), (240, 0), (460, -208), (392, -232)];

/// Microsoft ADPCM: per block and channel a predictor index, delta and two
/// history samples, then nibbles (high first) interleaved by channel.
fn ms_adpcm(raw: &[u8], ch: usize, align: usize, extra: &[u8]) -> Result<Vec<i16>, AudioError> {
    let mut coefs: Vec<(i32, i32)> = MS_COEF.to_vec();
    if extra.len() >= 4 {
        let n = u16le(extra, 2) as usize;
        if extra.len() >= 4 + 4 * n && n > 0 {
            coefs = (0..n).map(|i| (i16::from_le_bytes([extra[4 + 4 * i], extra[5 + 4 * i]]) as i32, i16::from_le_bytes([extra[6 + 4 * i], extra[7 + 4 * i]]) as i32)).collect();
        }
    }
    if ch == 0 || ch > 2 || align < 7 * ch {
        return Err(AudioError::Format(format!("ms adpcm: bad block align {align}")));
    }
    let per_block = (align - 7 * ch) * 2 / ch + 2;
    let mut out = Vec::new();
    for block in raw.chunks_exact(align) {
        let mut c1 = [0i32; 2];
        let mut c2 = [0i32; 2];
        let mut delta = [0i32; 2];
        let mut s1 = [0i32; 2];
        let mut s2 = [0i32; 2];
        for c in 0..ch {
            let pi = block[c] as usize;
            let (a, b) = *coefs.get(pi).ok_or_else(|| AudioError::Format("ms adpcm: bad predictor".into()))?;
            c1[c] = a;
            c2[c] = b;
            delta[c] = i16::from_le_bytes([block[ch + 2 * c], block[ch + 2 * c + 1]]) as i32;
            s1[c] = i16::from_le_bytes([block[3 * ch + 2 * c], block[3 * ch + 2 * c + 1]]) as i32;
            s2[c] = i16::from_le_bytes([block[5 * ch + 2 * c], block[5 * ch + 2 * c + 1]]) as i32;
        }
        for c in 0..ch { out.push(s2[c] as i16); }
        for c in 0..ch { out.push(s1[c] as i16); }
        let mut c = 0usize;
        for &b in &block[7 * ch..] {
            for nib in [b >> 4, b & 15] {
                let signed = if nib & 8 != 0 { nib as i32 - 16 } else { nib as i32 };
                let pred = ((s1[c] * c1[c] + s2[c] * c2[c]) >> 8) + signed * delta[c];
                let s = pred.clamp(-32768, 32767);
                s2[c] = s1[c];
                s1[c] = s;
                delta[c] = ((MS_ADAPT[nib as usize] * delta[c]) >> 8).max(16);
                out.push(s as i16);
                c = (c + 1) % ch;
            }
        }
        debug_assert_eq!(out.len() % ch, 0);
        let _ = per_block;
    }
    Ok(out)
}

/// A 16-bit PCM WAV file.
pub fn write_i16(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut v = Vec::with_capacity(44 + data_len as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&WAVE_FORMAT_PCM.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
    v.extend_from_slice(&(channels * 2).to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

/// A 32-bit float WAV file.
pub fn write_f32(rate: u32, channels: u16, samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 4) as u32;
    let mut v = Vec::with_capacity(44 + data_len as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&WAVE_FORMAT_IEEE_FLOAT.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * channels as u32 * 4).to_le_bytes());
    v.extend_from_slice(&(channels * 4).to_le_bytes());
    v.extend_from_slice(&32u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Samples;

    #[test]
    fn pcm16_roundtrip_and_odd_chunks() {
        let s: Vec<i16> = (0..1000).map(|i| ((i * 37) % 65536 - 32768) as i16).collect();
        let mut f = write_i16(44100, 2, &s);
        // Append an odd-sized chunk without its pad byte, as four shipped files do.
        f.extend_from_slice(b"bext");
        f.extend_from_slice(&3u32.to_le_bytes());
        f.extend_from_slice(&[1, 2, 3]);
        let (info, snd) = decode(&f).unwrap();
        assert_eq!(info.format, WAVE_FORMAT_PCM);
        assert_eq!(info.chunks.len(), 3);
        assert_eq!(snd.frames(), 500);
        assert_eq!(snd.samples, Samples::I16(s));
    }

    #[test]
    fn truncated_data_and_partial_frame() {
        let s: Vec<i16> = (0..100).map(|i| i as i16).collect();
        let mut f = write_i16(11025, 1, &s);
        f.truncate(f.len() - 3); // cut 1.5 samples
        let (info, snd) = decode(&f).unwrap();
        assert_eq!(info.declared_len, 200);
        assert_eq!(info.data_len, 197);
        assert_eq!(snd.frames(), 98);
    }

    #[test]
    fn pcm8_widening() {
        let mut f = write_i16(8000, 1, &[]);
        f[34] = 8; // bits
        f[32] = 1; // block align
        f.extend_from_slice(&[0, 128, 255]);
        let n = f.len() as u32 - 44;
        f[40..44].copy_from_slice(&n.to_le_bytes());
        let (_, snd) = decode(&f).unwrap();
        assert_eq!(snd.samples, Samples::I16(vec![-32768, 0, 127 << 8]));
    }

    #[test]
    fn ima_adpcm_block() {
        // One mono block: header (pred 0, index 0) and 4 bytes = 8 nibbles of 7 (max positive).
        let block = [0u8, 0, 0, 0, 0x77, 0x77, 0x77, 0x77];
        let out = ima_adpcm(&block, 1, 8).unwrap();
        assert_eq!(out.len(), 9);
        // step 7: diff = 7>>3 + 7 + 3 + 1 = 11; index 0 -> 8.
        assert_eq!(out[0], 0);
        assert_eq!(out[1], 11);
        // step 16 (index 8): diff = 2 + 16 + 8 + 4 = 30.
        assert_eq!(out[2], 41);
    }
}
