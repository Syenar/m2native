//! Decryption of Majesty 2's encrypted `.pak` files.
//!
//! Traced in Majesty2.exe with REA (`FileSystem::Crypt` and
//! `FileSystem::Secure`); see `docs/formats.md`. In short:
//!
//! 1. The key name is the pak's file name, lowercased, without folders.
//! 2. `MD5(name || u32 LE file size)` is looked up in a 32-entry table that
//!    Majesty2.exe builds with obfuscated code (`PakExeDecryptPassword`).
//!    Table entries are stored XOR a run-time 32-bit mask; each entry holds
//!    a 16-byte digest and the 16-byte AES key that goes with it.
//! 3. The XOR of the key's eight u16 words is a check word. If it equals the
//!    file's first two bytes, the pak is stored in plain form. Otherwise the
//!    whole file is a sequence of 16-byte blocks, each decrypted as
//!    `whiten_out(AES128_decrypt(whiten_in(block)))`.
//!
//! m2native ships none of this data. The table is read from the player's own
//! Majesty2.exe, and the mask is recovered from the player's own paks.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use aes::cipher::{generic_array::GenericArray, BlockDecrypt, KeyInit};
use aes::Aes128;
use md5::{Digest, Md5};

use crate::VfsError;

/// One `PakExeDecryptPassword` entry, still masked.
#[derive(Clone, Copy)]
struct Entry {
    digest: [u8; 16],
    key: [u8; 16],
}

/// The key table from a Majesty2.exe, plus the mask once it is known.
pub struct KeyTable {
    entries: Vec<Entry>,
    mask: Option<[u8; 4]>,
}

fn xor_mask(b: &[u8; 16], m: [u8; 4]) -> [u8; 16] {
    let mut o = *b;
    for (i, x) in o.iter_mut().enumerate() {
        *x ^= m[i % 4];
    }
    o
}

/// Map a virtual address to a file offset using the PE section table.
fn va_to_offset(exe: &[u8], va: u32) -> Option<usize> {
    let rd16 = |o: usize| exe.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let rd32 = |o: usize| exe.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let pe = rd32(0x3c)? as usize;
    if exe.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let nsec = rd16(pe + 6)? as usize;
    let opt = rd16(pe + 20)? as usize;
    let image_base = rd32(pe + 24 + 28)?;
    let rva = va.checked_sub(image_base)?;
    let sec = pe + 24 + opt;
    for i in 0..nsec {
        let s = sec + i * 40;
        let vsize = rd32(s + 8)?;
        let vaddr = rd32(s + 12)?;
        let raw = rd32(s + 20)?;
        if rva >= vaddr && rva < vaddr + vsize {
            return Some((rva - vaddr + raw) as usize);
        }
    }
    None
}

impl KeyTable {
    /// Read the table from Majesty2.exe.
    ///
    /// The table is found by its dispatch code, not by its contents:
    /// `mov edx, TABLE; add edx, [ebp-0x434]; inc edx; dec edx; push edx;
    /// stc; jnc +1; ret`. Each of the 32 entries is a block of 0x82 bytes of
    /// `mov byte [ebx], imm8; inc ebx` writing 16 digest bytes, then 16 key bytes.
    pub fn from_exe(exe: &[u8]) -> Option<Self> {
        const TAIL: [u8; 13] = [0x03, 0x95, 0xcc, 0xfb, 0xff, 0xff, 0x42, 0x4a, 0x52, 0xf9, 0x73, 0x01, 0xc3];
        let at = exe.windows(18).position(|w| w[0] == 0xba && w[5..] == TAIL)?;
        let va = u32::from_le_bytes([exe[at + 1], exe[at + 2], exe[at + 3], exe[at + 4]]);
        let start = va_to_offset(exe, va)?;
        let mut entries = Vec::with_capacity(32);
        for k in 0..32 {
            let block = exe.get(start + k * 0x82..start + k * 0x82 + 128)?;
            let mut bytes = [0u8; 32];
            for (i, b) in bytes.iter_mut().enumerate() {
                let ins = &block[i * 4..i * 4 + 3];
                if ins[0] != 0xc6 || ins[1] != 0x03 {
                    return None;
                }
                *b = ins[2];
            }
            let mut digest = [0u8; 16];
            let mut key = [0u8; 16];
            digest.copy_from_slice(&bytes[..16]);
            key.copy_from_slice(&bytes[16..]);
            entries.push(Entry { digest, key });
        }
        Some(Self { entries, mask: None })
    }

    pub fn load(exe_path: &Path) -> Result<Self, VfsError> {
        let exe = std::fs::read(exe_path).map_err(|e| VfsError::io(exe_path, e))?;
        Self::from_exe(&exe)
            .ok_or_else(|| VfsError::Format(exe_path.to_owned(), "pak key table not found in this Majesty2.exe".into()))
    }

    fn digest_for(path: &Path, size: u64) -> [u8; 16] {
        let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mut h = Md5::new();
        h.update(name.as_bytes());
        h.update((size as u32).to_le_bytes());
        h.finalize().into()
    }

    /// The masked entry whose digest XOR this pak's digest is one repeated
    /// dword; that dword is the mask. Every pak in the game satisfies this.
    fn find(&self, digest: &[u8; 16]) -> Option<(usize, [u8; 4])> {
        self.entries.iter().enumerate().find_map(|(k, e)| {
            let m = [e.digest[0] ^ digest[0], e.digest[1] ^ digest[1], e.digest[2] ^ digest[2], e.digest[3] ^ digest[3]];
            (xor_mask(&e.digest, m) == *digest).then_some((k, m))
        })
    }

    /// Work out how to read a pak: plain, or encrypted with a key.
    pub fn open(&mut self, path: &Path) -> Result<PakSource, VfsError> {
        let mut f = File::open(path).map_err(|e| VfsError::io(path, e))?;
        let size = f.metadata().map_err(|e| VfsError::io(path, e))?.len();
        let mut w = [0u8; 2];
        f.read_exact(&mut w).map_err(|e| VfsError::io(path, e))?;
        let first = u16::from_le_bytes(w);
        let digest = Self::digest_for(path, size);
        let (k, m) = self.find(&digest).ok_or_else(|| {
            VfsError::Format(path.to_owned(), "no key for this pak in Majesty2.exe (renamed or modified file?)".into())
        })?;
        match self.mask {
            None => self.mask = Some(m),
            Some(prev) if prev != m => {
                return Err(VfsError::Format(path.to_owned(), "pak key mask differs from other paks".into()))
            }
            _ => {}
        }
        let key = xor_mask(&self.entries[k].key, m);
        let check = key.chunks(2).fold(0u16, |a, c| a ^ u16::from_le_bytes([c[0], c[1]]));
        f.seek(SeekFrom::Start(0)).map_err(|e| VfsError::io(path, e))?;
        Ok(if check == first {
            PakSource::Plain(f)
        } else {
            PakSource::Encrypted(DecryptingFile::new(f, size, &key))
        })
    }
}

/// A pak file opened for reading, decrypted on the fly when needed.
pub enum PakSource {
    Plain(File),
    Encrypted(DecryptingFile),
}

impl PakSource {
    pub fn is_encrypted(&self) -> bool {
        matches!(self, PakSource::Encrypted(_))
    }
}

impl Read for PakSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            PakSource::Plain(f) => f.read(buf),
            PakSource::Encrypted(f) => f.read(buf),
        }
    }
}

impl Seek for PakSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        match self {
            PakSource::Plain(f) => f.seek(pos),
            PakSource::Encrypted(f) => f.seek(pos),
        }
    }
}

/// Random-access reader over an encrypted pak. Blocks are independent, so
/// any range can be decrypted by reading the 16-byte blocks that cover it.
pub struct DecryptingFile {
    file: File,
    size: u64,
    pos: u64,
    cipher: Aes128,
}

impl DecryptingFile {
    fn new(file: File, size: u64, key: &[u8; 16]) -> Self {
        Self { file, size, pos: 0, cipher: Aes128::new(GenericArray::from_slice(key)) }
    }

    fn decrypt_blocks(&self, data: &mut [u8]) {
        for b in data.chunks_exact_mut(16) {
            for j in 0..15 {
                b[j] ^= b[j + 1];
            }
            self.cipher.decrypt_block(GenericArray::from_mut_slice(b));
            for j in (1..16).rev() {
                b[j] ^= b[j - 1];
            }
        }
    }
}

impl Read for DecryptingFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.size || buf.is_empty() {
            return Ok(0);
        }
        let want = (buf.len() as u64).min(self.size - self.pos);
        let start = self.pos & !15;
        let end = ((self.pos + want + 15) & !15).min(self.size);
        let mut tmp = vec![0u8; (end - start) as usize];
        self.file.seek(SeekFrom::Start(start))?;
        self.file.read_exact(&mut tmp)?;
        let whole = tmp.len() & !15;
        self.decrypt_blocks(&mut tmp[..whole]);
        // A trailing partial block (none in shipped paks) is left as stored,
        // as the game's block loop only handles whole 16-byte blocks.
        let skip = (self.pos - start) as usize;
        let n = (want as usize).min(tmp.len() - skip);
        buf[..n].copy_from_slice(&tmp[skip..skip + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for DecryptingFile {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let p = match pos {
            SeekFrom::Start(p) => p as i128,
            SeekFrom::End(d) => self.size as i128 + d as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
        };
        if p < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start"));
        }
        self.pos = p as u64;
        Ok(self.pos)
    }
}
