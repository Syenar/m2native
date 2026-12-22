//! Decoded sample data shared by the decoders, the mixer and the renderer.

/// A decoded sound: interleaved frames of `channels` samples at `rate` Hz.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub rate: u32,
    pub channels: u16,
    pub samples: Samples,
}

/// Sample storage. PCM data stays in its integer form so decodes can be
/// compared bit for bit with a reference decoder.
#[derive(Debug, Clone, PartialEq)]
pub enum Samples {
    /// 16-bit PCM and ADPCM output. 8-bit sources are widened the way Miles
    /// widens them, `(x - 128) << 8`.
    I16(Vec<i16>),
    /// 24/32-bit integer and float sources, and MP3 output: floats where
    /// full scale is 1.0.
    F32(Vec<f32>),
}

impl Samples {
    pub fn len(&self) -> usize {
        match self {
            Samples::I16(v) => v.len(),
            Samples::F32(v) => v.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Sound {
    pub fn new_i16(rate: u32, channels: u16, data: Vec<i16>) -> Self {
        Sound { rate, channels, samples: Samples::I16(data) }
    }
    pub fn new_f32(rate: u32, channels: u16, data: Vec<f32>) -> Self {
        Sound { rate, channels, samples: Samples::F32(data) }
    }
    /// Number of frames (samples per channel).
    pub fn frames(&self) -> usize {
        if self.channels == 0 { 0 } else { self.samples.len() / self.channels as usize }
    }
    /// Length in seconds.
    pub fn duration(&self) -> f64 {
        if self.rate == 0 { 0.0 } else { self.frames() as f64 / self.rate as f64 }
    }
    /// Length in milliseconds, truncated, as Miles reports sample lengths.
    pub fn duration_ms(&self) -> u32 {
        if self.rate == 0 { 0 } else { (self.frames() as u64 * 1000 / self.rate as u64) as u32 }
    }
    /// Sample `i` of the interleaved data as a float (16-bit full scale = 32768).
    #[inline]
    pub fn sample(&self, i: usize) -> f32 {
        match &self.samples {
            Samples::I16(v) => v[i] as f32 * (1.0 / 32768.0),
            Samples::F32(v) => v[i],
        }
    }
    /// Frame `f`, channel `c` as a float; channels past the last repeat the last one.
    #[inline]
    pub fn frame_sample(&self, f: usize, c: usize) -> f32 {
        let ch = self.channels as usize;
        self.sample(f * ch + c.min(ch - 1))
    }
    /// All samples as floats.
    pub fn to_f32(&self) -> Vec<f32> {
        match &self.samples {
            Samples::I16(v) => v.iter().map(|&s| s as f32 * (1.0 / 32768.0)).collect(),
            Samples::F32(v) => v.clone(),
        }
    }
    /// All samples as 16-bit integers (floats are scaled by 32768, rounded to
    /// nearest and clamped).
    pub fn to_i16(&self) -> Vec<i16> {
        match &self.samples {
            Samples::I16(v) => v.clone(),
            Samples::F32(v) => v.iter().map(|&s| f32_to_i16(s)).collect(),
        }
    }
    /// Size in bytes of the data as Miles holds it (16-bit samples).
    pub fn byte_len(&self) -> usize {
        self.samples.len() * 2
    }
}

/// Float to 16-bit with rounding to nearest and clamping.
#[inline]
pub fn f32_to_i16(s: f32) -> i16 {
    let v = (s * 32768.0).round();
    if v >= 32767.0 { 32767 } else if v <= -32768.0 { -32768 } else { v as i16 }
}
