//! Reader for Majesty 2 `.anm` bone animations.
//!
//! Traced with REA in scene.dll (bone_ani_state_binary.cpp):
//!
//! * The loader (0x100226a0) reads `"EANM"` and an `i32` version that must be
//!   at least `0x60001`, then tagged chunks until the end of the file.
//! * The chunk switch (0x100223c0) knows:
//!   * `FRMS`: `i32` number of frames.
//!   * `BMAP`: `i32` bone count (at most 255), then bone names. A `_lodN`
//!     suffix is cut off and N kept as the bone's level of detail.
//!   * `FRM2` (0x10022150): one key frame. `u16` frame number, `u8` number of
//!     bone keys, then per key a `u8` index into `BMAP`, a `u16` flags word
//!     and the data the flags select (see [`key`]).
//!   * `FRMN`: an older key frame layout, not used by the shipped files.
//!
//! Strings are a `u8` length followed by that many bytes.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AnimError {
    #[error("unexpected end of data at offset {0}")]
    Eof(usize),
    #[error("not an animation (magic {0:?})")]
    Magic(String),
    #[error("unsupported animation version {0:#x}")]
    Version(u32),
    #[error("unknown chunk {tag:?} at offset {at}")]
    UnknownChunk { at: usize, tag: String },
    #[error("invalid animation: {0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, AnimError>;

/// Flag bits of a bone key in `FRM2`.
pub mod key {
    /// Followed by a translation, 3 floats.
    pub const TRANSLATION: u16 = 0x01;
    /// Followed by a rotation as quaternion x, y, z (3 floats); w is
    /// `sqrt(|1 - x² - y² - z²|)`.
    pub const ROTATION: u16 = 0x02;
    /// Passed to the key setter with the transform (meaning not traced yet).
    pub const FLAG_4: u16 = 0x04;
    /// 0x08 and 0x10 make the game add a per-bone frame entry, storing
    /// whether 0x08 was set (meaning not traced yet).
    pub const FLAG_8: u16 = 0x08;
    pub const FLAG_10: u16 = 0x10;
    /// Followed by an `i32` size and that many bytes of user data.
    pub const USER_DATA: u16 = 0x20;
}

#[derive(Debug, Clone, PartialEq)]
pub struct BoneKey {
    pub bone: u8,
    pub flags: u16,
    pub translation: Option<[f32; 3]>,
    /// Quaternion as x, y, z, w.
    pub rotation: Option<[f32; 4]>,
    pub user_data: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KeyFrame {
    pub frame: u16,
    pub keys: Vec<BoneKey>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub name: String,
    /// From a `_lodN` suffix on the stored name.
    pub lod: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    pub version: u32,
    pub frame_count: u32,
    pub bones: Vec<Bone>,
    pub frames: Vec<KeyFrame>,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.data.len()).ok_or(AnimError::Eof(self.pos))?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn f32s<const N: usize>(&mut self) -> Result<[f32; N]> {
        let b = self.bytes(4 * N)?;
        Ok(std::array::from_fn(|k| f32::from_le_bytes(b[4 * k..4 * k + 4].try_into().unwrap())))
    }
    fn string(&mut self) -> Result<String> {
        let n = self.u8()? as usize;
        Ok(self.bytes(n)?.iter().map(|&b| b as char).collect())
    }
}

pub fn parse(data: &[u8]) -> Result<Animation> {
    let mut r = Reader { data, pos: 0 };
    let magic = r.bytes(4)?;
    if magic != b"EANM" {
        return Err(AnimError::Magic(String::from_utf8_lossy(magic).into()));
    }
    let version = r.u32()?;
    if version < 0x60001 {
        return Err(AnimError::Version(version));
    }
    let mut a = Animation { version, frame_count: 0, bones: Vec::new(), frames: Vec::new() };
    while r.pos < data.len() {
        let at = r.pos;
        match r.bytes(4)? {
            b"FRMS" => {
                let n = r.u32()? as i32;
                if n < 1 {
                    return Err(AnimError::Invalid("at least one frame required".into()));
                }
                a.frame_count = n as u32;
            }
            b"BMAP" => {
                let n = r.u32()?;
                if n > 255 {
                    return Err(AnimError::Invalid(format!("{n} animated bones (limit 255)")));
                }
                for _ in 0..n {
                    let mut name = r.string()?;
                    let mut lod = None;
                    if let Some(i) = name.rfind("_lod") {
                        lod = name[i + 4..].parse().ok();
                        name.truncate(i);
                    }
                    a.bones.push(Bone { name, lod });
                }
            }
            b"FRM2" => {
                let frame = r.u16()?;
                let n = r.u8()?;
                let mut keys = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    let bone = r.u8()?;
                    if bone as usize >= a.bones.len() {
                        return Err(AnimError::Invalid(format!("bone index {bone} at offset {}", r.pos - 1)));
                    }
                    let flags = r.u16()?;
                    let translation = if flags & key::TRANSLATION != 0 { Some(r.f32s::<3>()?) } else { None };
                    let rotation = if flags & key::ROTATION != 0 {
                        let [x, y, z] = r.f32s::<3>()?;
                        Some([x, y, z, (1.0 - x * x - y * y - z * z).abs().sqrt()])
                    } else {
                        None
                    };
                    let user_data = if flags & key::USER_DATA != 0 {
                        let n = r.u32()? as usize;
                        Some(r.bytes(n)?.to_vec())
                    } else {
                        None
                    };
                    keys.push(BoneKey { bone, flags, translation, rotation, user_data });
                }
                a.frames.push(KeyFrame { frame, keys });
            }
            t => return Err(AnimError::UnknownChunk { at, tag: String::from_utf8_lossy(t).into() }),
        }
    }
    if a.frames.is_empty() {
        return Err(AnimError::Invalid("empty animation frames".into()));
    }
    Ok(a)
}

/// Per-bone key tracks of an [`Animation`], for sampling at any time.
#[derive(Debug, Clone)]
pub struct Clip {
    pub frame_count: u32,
    /// Names from `BMAP`, in track order.
    pub bones: Vec<String>,
    tracks: Vec<Vec<(f32, Option<[f32; 3]>, Option<[f32; 4]>)>>,
}

impl Clip {
    pub fn new(a: &Animation) -> Clip {
        let mut tracks = vec![Vec::new(); a.bones.len()];
        for f in &a.frames {
            for k in &f.keys {
                if let Some(t) = tracks.get_mut(k.bone as usize) {
                    t.push((f.frame as f32, k.translation, k.rotation));
                }
            }
        }
        for t in &mut tracks {
            t.sort_by(|a: &(f32, _, _), b| a.0.total_cmp(&b.0));
        }
        Clip { frame_count: a.frame_count, bones: a.bones.iter().map(|b| b.name.clone()).collect(), tracks }
    }

    /// Bone-local translation and rotation (quaternion x, y, z, w) of track
    /// `bone` at `frame`, interpolated linearly between its keys (provisional:
    /// the engine's interpolation is not traced yet). `None` where the track
    /// has no data.
    pub fn sample(&self, bone: usize, frame: f32) -> (Option<[f32; 3]>, Option<[f32; 4]>) {
        let Some(t) = self.tracks.get(bone).filter(|t| !t.is_empty()) else { return (None, None) };
        let i = t.partition_point(|k| k.0 <= frame);
        if i == 0 {
            return (t[0].1, t[0].2);
        }
        if i == t.len() {
            return (t[i - 1].1, t[i - 1].2);
        }
        let (a, b) = (&t[i - 1], &t[i]);
        let s = ((frame - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0);
        let tr = match (a.1, b.1) {
            (Some(x), Some(y)) => Some(std::array::from_fn(|k| x[k] + (y[k] - x[k]) * s)),
            (x, y) => x.or(y),
        };
        let rot = match (a.2, b.2) {
            (Some(x), Some(mut y)) => {
                if x.iter().zip(&y).map(|(p, q)| p * q).sum::<f32>() < 0.0 {
                    y = y.map(|v| -v);
                }
                let q: [f32; 4] = std::array::from_fn(|k| x[k] + (y[k] - x[k]) * s);
                let n = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
                Some(q.map(|v| v / n))
            }
            (x, y) => x.or(y),
        };
        (tr, rot)
    }
}
