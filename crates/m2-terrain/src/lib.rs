//! Readers for Majesty 2 map terrain files, traced with REA in scene.dll.
//!
//! * `.heightmap`: `xScene::xLand::eHeightmap::Load` (0x100b6810,
//!   land_heightmap.cpp) and its string-map helper (0x100b7b00).
//! * `.grass`: `xScene::xLand::xGrass::eManager::Load` (0x100a9d50,
//!   land_grass.cpp) and `Store` (0x100a9390).
//!
//! Strings are a `u8` length followed by that many bytes.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum TerrainError {
    #[error("unexpected end of data at offset {0}")]
    Eof(usize),
    #[error("expected {expected} at offset {at}, found {found:?}")]
    Magic { at: usize, expected: &'static str, found: String },
    #[error("unsupported heightmap version {0}")]
    Version(u8),
    #[error("invalid terrain data: {0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, TerrainError>;

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.data.len()).ok_or(TerrainError::Eof(self.pos))?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn expect(&mut self, magic: &'static str) -> Result<()> {
        let at = self.pos;
        let t = self.bytes(4)?;
        if t != magic.as_bytes() {
            return Err(TerrainError::Magic { at, expected: magic, found: String::from_utf8_lossy(t).into() });
        }
        Ok(())
    }
    fn peek(&self, magic: &str) -> bool {
        self.data.get(self.pos..self.pos + 4) == Some(magic.as_bytes())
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
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String> {
        let n = self.u8()? as usize;
        Ok(self.bytes(n)?.iter().map(|&b| b as char).collect())
    }
}

/// One terrain sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cell {
    /// Height in centimetres.
    pub height: i16,
    /// Id into [`Heightmap::passability`] (`MAP0`).
    pub pass: u8,
    /// Id into [`Heightmap::layer2`] (`MAP1`).
    pub layer2: u8,
}

#[derive(Debug, Clone)]
pub struct Heightmap {
    pub version: u8,
    /// Distance between samples in centimetres.
    pub cell_size_cm: u8,
    pub width: u16,
    pub height: u16,
    /// Two floats after the size (eHeightmap+0x24/0x28). Sample (0, 0) sits
    /// at world (-params[0], -params[1]): checked against every shipped map's
    /// land mesh and the explicit heights of placed entities.
    pub params: [f32; 2],
    /// `MAP0`: id and name of each passability class (`ground`, `no_pass`,
    /// `shallow_water`, `water`, `fly_over`...).
    pub passability: Vec<(u8, String)>,
    /// `MAP1`: id and name of a second per-cell class.
    pub layer2: Vec<(u8, String)>,
    /// `width * height` samples, row by row.
    pub cells: Vec<Cell>,
}

impl Heightmap {
    pub fn cell(&self, x: usize, y: usize) -> Cell {
        self.cells[y * self.width as usize + x]
    }
    /// Sample spacing in metres (the game multiplies by 0.01).
    pub fn spacing(&self) -> f32 {
        self.cell_size_cm as f32 * 0.01
    }
    /// Height of a sample in metres.
    pub fn height_m(&self, x: usize, y: usize) -> f32 {
        self.cell(x, y).height as f32 * 0.01
    }

    /// Ground height at a world position, bilinear between samples.
    pub fn ground(&self, x: f32, y: f32) -> f32 {
        let sp = self.spacing();
        let fx = ((x + self.params[0]) / sp).clamp(0.0, (self.width - 1) as f32);
        let fy = ((y + self.params[1]) / sp).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width as usize - 1), (y0 + 1).min(self.height as usize - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let a = self.height_m(x0, y0) * (1.0 - tx) + self.height_m(x1, y0) * tx;
        let b = self.height_m(x0, y1) * (1.0 - tx) + self.height_m(x1, y1) * tx;
        a * (1.0 - ty) + b * ty
    }
}

fn string_map(r: &mut Reader, tag: &'static str) -> Result<Vec<(u8, String)>> {
    r.expect(tag)?;
    let n = r.u8()?;
    (0..n).map(|_| Ok((r.u8()?, r.string()?))).collect()
}

pub fn parse_heightmap(data: &[u8]) -> Result<Heightmap> {
    let mut r = Reader { data, pos: 0 };
    r.expect("HMAP")?;
    let version = r.u8()?;
    if version != 2 {
        return Err(TerrainError::Version(version));
    }
    let cell_size_cm = r.u8()?;
    let width = r.u16()?;
    let height = r.u16()?;
    if width as i16 <= 0 || height as i16 <= 0 {
        return Err(TerrainError::Invalid(format!("size {width}x{height}")));
    }
    let params = [r.f32()?, r.f32()?];
    let passability = string_map(&mut r, "MAP0")?;
    let layer2 = string_map(&mut r, "MAP1")?;
    r.expect("GRID")?;
    let n = width as usize * height as usize;
    let raw = r.bytes(n * 4)?;
    let cells = raw
        .chunks_exact(4)
        .map(|c| Cell { height: i16::from_le_bytes([c[0], c[1]]), pass: c[2], layer2: c[3] })
        .collect();
    if r.pos != data.len() {
        return Err(TerrainError::Invalid(format!("{} bytes after the grid", data.len() - r.pos)));
    }
    Ok(Heightmap { version, cell_size_cm, width, height, params, passability, layer2, cells })
}

/// A grass cell as stored: `has_grass` is bit 27, the pattern index the low
/// 12 bits and the pattern variant bits 12..15. The game keeps the other
/// bits as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GrassCell(pub u32);

impl GrassCell {
    pub fn has_grass(self) -> bool {
        self.0 & (1 << 27) != 0
    }
    pub fn pattern(self) -> u16 {
        (self.0 & 0xfff) as u16
    }
    pub fn variant(self) -> u8 {
        ((self.0 >> 12) & 0xf) as u8
    }
}

#[derive(Debug, Clone)]
pub struct Grass {
    /// Pattern names (`PMAP`); cells index into this list.
    pub patterns: Vec<String>,
    /// Covered rectangle in grass cells: x0, y0, x1, y1 (exclusive).
    pub rect: [i32; 4],
    /// Stored after the rectangle at eManager+0x10 (meaning not traced yet).
    pub param: f32,
    /// `(x1 - x0) * (y1 - y0)` cells, row by row.
    pub cells: Vec<GrassCell>,
}

impl Grass {
    pub fn width(&self) -> usize {
        (self.rect[2] - self.rect[0]) as usize
    }
    pub fn height(&self) -> usize {
        (self.rect[3] - self.rect[1]) as usize
    }
}

pub fn parse_grass(data: &[u8]) -> Result<Grass> {
    let mut r = Reader { data, pos: 0 };
    r.expect("GRAS")?;
    let mut patterns = Vec::new();
    if r.peek("PMAP") {
        r.pos += 4;
        let n = r.u32()?;
        for _ in 0..n {
            patterns.push(r.string()?);
        }
    }
    let mut rect = [0i32; 4];
    for v in &mut rect {
        *v = r.u32()? as i32;
    }
    if rect[2] < rect[0] || rect[3] < rect[1] {
        return Err(TerrainError::Invalid(format!("rectangle {rect:?}")));
    }
    let param = r.f32()?;
    let n = (rect[2] - rect[0]) as usize * (rect[3] - rect[1]) as usize;
    let cells: Vec<GrassCell> =
        r.bytes(n * 4)?.chunks_exact(4).map(|c| GrassCell(u32::from_le_bytes(c.try_into().unwrap()))).collect();
    if r.pos != data.len() {
        return Err(TerrainError::Invalid(format!("{} bytes after the cells", data.len() - r.pos)));
    }
    if let Some(c) = cells.iter().find(|c| c.has_grass() && !patterns.is_empty() && c.pattern() as usize >= patterns.len()) {
        return Err(TerrainError::Invalid(format!("pattern {} of {}", c.pattern(), patterns.len())));
    }
    Ok(Grass { patterns, rect, param, cells })
}
