//! Minimal ZIP reader for Majesty 2 `.pak` archives.
//!
//! The plain paks are ordinary PKZIP archives (stored or deflated, no
//! encryption flags), as the game's io.dll mounts them through a bundled
//! minizip/zlib 1.2.3. Only the subset the game uses is implemented: the end
//! of central directory record, central directory entries, local headers,
//! method 0 (store) and method 8 (deflate). ZIP64 is not used by any shipped
//! pak and is rejected.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use flate2::read::DeflateDecoder;

use crate::crypt::PakSource;
use crate::VfsError;

const EOCD_SIG: u32 = 0x0605_4b50;
const CDIR_SIG: u32 = 0x0201_4b50;
const LOCAL_SIG: u32 = 0x0403_4b50;

/// One file entry in a ZIP central directory.
#[derive(Debug, Clone)]
pub struct ZipEntry {
    /// Name as stored, with `/` separators.
    pub name: String,
    pub method: u16,
    pub crc32: u32,
    pub compressed_size: u32,
    pub size: u32,
    pub local_header_offset: u32,
}

impl ZipEntry {
    pub fn is_dir(&self) -> bool {
        self.name.ends_with('/')
    }
}

/// An opened ZIP archive: its path and central directory.
pub struct ZipArchive {
    path: PathBuf,
    entries: Vec<ZipEntry>,
    file: Mutex<PakSource>,
    encrypted: bool,
}

impl std::fmt::Debug for ZipArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZipArchive")
            .field("path", &self.path)
            .field("entries", &self.entries.len())
            .field("encrypted", &self.encrypted)
            .finish()
    }
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

impl ZipArchive {
    /// Open a plain ZIP file.
    pub fn open(path: &Path) -> Result<Self, VfsError> {
        let f = File::open(path).map_err(|e| VfsError::io(path, e))?;
        Self::from_source(path, PakSource::Plain(f))
    }

    /// Open a ZIP from a plain or decrypting source.
    pub fn from_source(path: &Path, mut f: PakSource) -> Result<Self, VfsError> {
        let encrypted = f.is_encrypted();
        let len = f.seek(SeekFrom::End(0)).map_err(|e| VfsError::io(path, e))?;
        // EOCD is 22 bytes plus an optional comment of up to 65535 bytes.
        let tail_len = len.min(22 + 65535);
        f.seek(SeekFrom::Start(len - tail_len)).map_err(|e| VfsError::io(path, e))?;
        let mut tail = vec![0u8; tail_len as usize];
        f.read_exact(&mut tail).map_err(|e| VfsError::io(path, e))?;
        let eocd = (0..=tail.len().saturating_sub(22))
            .rev()
            .find(|&i| u32le(&tail, i) == EOCD_SIG)
            .ok_or_else(|| VfsError::Format(path.to_owned(), "no end of central directory".into()))?;
        let count = u16le(&tail, eocd + 10) as usize;
        let cd_size = u32le(&tail, eocd + 12) as u64;
        let cd_off = u32le(&tail, eocd + 16) as u64;
        if count == 0xffff || cd_off == 0xffff_ffff {
            return Err(VfsError::Format(path.to_owned(), "ZIP64 is not supported".into()));
        }
        f.seek(SeekFrom::Start(cd_off)).map_err(|e| VfsError::io(path, e))?;
        let mut cd = vec![0u8; cd_size as usize];
        f.read_exact(&mut cd).map_err(|e| VfsError::io(path, e))?;

        let mut entries = Vec::with_capacity(count);
        let mut p = 0usize;
        for _ in 0..count {
            if p + 46 > cd.len() || u32le(&cd, p) != CDIR_SIG {
                return Err(VfsError::Format(path.to_owned(), format!("bad central directory entry at {p}")));
            }
            let flags = u16le(&cd, p + 8);
            let method = u16le(&cd, p + 10);
            let crc32 = u32le(&cd, p + 16);
            let compressed_size = u32le(&cd, p + 20);
            let size = u32le(&cd, p + 24);
            let name_len = u16le(&cd, p + 28) as usize;
            let extra_len = u16le(&cd, p + 30) as usize;
            let comment_len = u16le(&cd, p + 32) as usize;
            let local_header_offset = u32le(&cd, p + 42);
            let raw = &cd[p + 46..p + 46 + name_len];
            // Names are CP-1251/ASCII in practice; keep bytes lossless as Latin-1.
            let name: String = raw.iter().map(|&b| b as char).collect::<String>().replace('\\', "/");
            if flags & 1 != 0 {
                return Err(VfsError::Format(path.to_owned(), format!("{name}: ZIP-level encryption is not expected")));
            }
            entries.push(ZipEntry { name, method, crc32, compressed_size, size, local_header_offset });
            p += 46 + name_len + extra_len + comment_len;
        }
        Ok(Self { path: path.to_owned(), entries, file: Mutex::new(f), encrypted })
    }

    /// True when the pak is stored encrypted on disk.
    pub fn is_encrypted(&self) -> bool {
        self.encrypted
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn entries(&self) -> &[ZipEntry] {
        &self.entries
    }

    /// Read and decompress one entry, verifying its CRC-32.
    pub fn read(&self, entry: &ZipEntry) -> Result<Vec<u8>, VfsError> {
        let path = &self.path;
        let mut f = self.file.lock().unwrap_or_else(|p| p.into_inner());
        f.seek(SeekFrom::Start(entry.local_header_offset as u64)).map_err(|e| VfsError::io(path, e))?;
        let mut lh = [0u8; 30];
        f.read_exact(&mut lh).map_err(|e| VfsError::io(path, e))?;
        if u32le(&lh, 0) != LOCAL_SIG {
            return Err(VfsError::Format(path.to_owned(), format!("{}: bad local header", entry.name)));
        }
        let skip = u16le(&lh, 26) as i64 + u16le(&lh, 28) as i64;
        f.seek(SeekFrom::Current(skip)).map_err(|e| VfsError::io(path, e))?;
        let mut comp = vec![0u8; entry.compressed_size as usize];
        f.read_exact(&mut comp).map_err(|e| VfsError::io(path, e))?;
        drop(f);
        let data = match entry.method {
            0 => comp,
            8 => {
                let mut out = Vec::with_capacity(entry.size as usize);
                DeflateDecoder::new(&comp[..])
                    .read_to_end(&mut out)
                    .map_err(|e| VfsError::Format(path.to_owned(), format!("{}: inflate: {e}", entry.name)))?;
                out
            }
            m => return Err(VfsError::Format(path.to_owned(), format!("{}: unsupported method {m}", entry.name))),
        };
        if data.len() != entry.size as usize {
            return Err(VfsError::Format(path.to_owned(), format!("{}: size mismatch", entry.name)));
        }
        let mut crc = flate2::Crc::new();
        crc.update(&data);
        if crc.sum() != entry.crc32 {
            return Err(VfsError::Format(path.to_owned(), format!("{}: CRC mismatch", entry.name)));
        }
        Ok(data)
    }
}
