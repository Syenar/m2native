//! The `.sav` layer cipher (`FileSystem::M2SaveLoad`).
//!
//! Writer Majesty2.exe 0x72f3e0, reader 0x72efc0 (docs/saves.md §7):
//!
//! * a file is the dword `m2s ` (0x2073326d), the version dword `v1.1`
//!   (0x312e3176), then the SDL text padded with zeros to a multiple of 16
//!   and encrypted in 16-byte blocks (ECB);
//! * the reader also takes a file without the magic as plain text, and
//!   refuses versions from `w1.1` (0x312e3177) up;
//! * the cipher is base.dll `xCrypt::eCipher`: `Init(const char*)`
//!   (0x1000f5f0) takes MD5 of the key string and sets up AES-128 with it
//!   (key schedule 0x1000e020 with 16 bytes, 10 rounds); `Decrypt`
//!   (0x1000f4d0) is one AES block;
//! * the key string is 15 bytes `~seed[i] ^ h`, a 0 byte replaced by `X`
//!   (0x58), where `seed` is 15 immediates in the reader and writer and `h`
//!   is the low byte of hash 0x751410 of the key name: for `v1.1` the file
//!   name (0x74ec30 keeps what follows the last `/` or `\`), for `v1.0` the
//!   whole path;
//! * 0x751410 is a table CRC without the usual inversions:
//!   `a = (a >> 8) + T[(c ^ a) & 0xff]` from `a = 0`, `T` at 0x8c6d80. With
//!   the standard CRC-32 table it gives the keys of all three layers of
//!   real saves (map.sav 0xf0, mission.sav 0xab, state.sav 0x0a).
//!
//! The plain text ends at the first zero byte: the writer pads with zeros,
//! and the last block of real files carries stray bytes after the padding.

use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes128;
use anyhow::{bail, Result};
use md5::{Digest, Md5};

/// `m2s ` as it is on disk.
pub const MAGIC: &[u8; 4] = b"m2s ";
/// `v1.1`, the version the shipped game writes.
pub const V11: &[u8; 4] = b"v1.1";
/// `v1.0`, read with the whole path as the key name.
pub const V10: &[u8; 4] = b"v1.0";

/// The 15 seed immediates of 0x72efc0 / 0x72f3e0, as read from the
/// player's Majesty2.exe (never shipped).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct KeySeed(pub [u8; 15]);

impl std::fmt::Debug for KeySeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeySeed(..)")
    }
}

/// MD5 of the shipped game's seed bytes, to recognise them in the exe.
const SEED_MD5: [u8; 16] = [
    0x02, 0x8a, 0xc0, 0x81, 0x2c, 0x54, 0x8f, 0xce, 0x48, 0x87, 0xb0, 0xcc, 0x00, 0x7f, 0x0e, 0x51,
];

impl KeySeed {
    /// Find the seed in the code of a Majesty2.exe. The reader 0x72efc0
    /// and writer 0x72f3e0 build it on the stack with 15 byte stores to
    /// consecutive slots (`[esp+0x10..0x1e]` at 0x72f115..0x72f165 in the
    /// shipped exe): `mov byte [esp+d], imm8` (`C6 44 24 d imm`) or, for
    /// repeated values, `mov al, imm8` (`B0 imm`) then `mov [esp+d], al`
    /// (`88 44 24 d`), with other instructions between them. Every run of
    /// such stores is tried; the one whose MD5 matches the shipped game's
    /// seed is taken.
    pub fn from_exe(exe: &[u8]) -> Option<KeySeed> {
        // (offset, displacement, value) of every store, scanning byte by byte.
        let mut stores: Vec<(usize, u8, u8)> = Vec::new();
        let mut al: Option<(usize, u8)> = None;
        let mut i = 0;
        while i + 5 <= exe.len() {
            match exe[i..i + 3] {
                [0xb0, v, _] => al = Some((i, v)),
                [0x88, 0x44, 0x24] => {
                    if let Some((_, v)) = al.filter(|(at, _)| i - at < 64) {
                        stores.push((i, exe[i + 3], v));
                    }
                }
                [0xc6, 0x44, 0x24] => stores.push((i, exe[i + 3], exe[i + 4])),
                _ => {}
            }
            i += 1;
        }
        for (j, &(start, _, _)) in stores.iter().enumerate() {
            let window = stores[j..].iter().take_while(|(at, _, _)| at - start < 128);
            if window.clone().count() < 15 {
                continue;
            }
            let mut slot: [Option<u8>; 256] = [None; 256];
            for &(_, d, v) in window {
                slot[d as usize] = Some(v);
            }
            let mut run = 0;
            for d in 0..256 {
                run = if slot[d].is_some() { run + 1 } else { 0 };
                if run >= 15 {
                    let mut s = [0u8; 15];
                    for (k, o) in s.iter_mut().enumerate() {
                        *o = slot[d + 1 - 15 + k].unwrap_or(0);
                    }
                    if Md5::digest(s).as_slice() == SEED_MD5 {
                        return Some(KeySeed(s));
                    }
                }
            }
        }
        None
    }

    /// The key string for hash byte `h`.
    pub fn key_string(&self, h: u8) -> [u8; 15] {
        let mut k = [0u8; 15];
        for (o, s) in k.iter_mut().zip(self.0) {
            let b = !s ^ h;
            *o = if b == 0 { 0x58 } else { b };
        }
        k
    }

    fn aes(&self, h: u8) -> Aes128 {
        let key = Md5::digest(self.key_string(h));
        Aes128::new(GenericArray::from_slice(&key))
    }
}

/// 0x751410 with the standard CRC-32 table (see the module notes).
pub fn name_hash(name: &[u8]) -> u32 {
    let mut a: u32 = 0;
    for &c in name {
        a = (a >> 8).wrapping_add(crc_table((c as u32 ^ a) & 0xff));
    }
    a
}

fn crc_table(n: u32) -> u32 {
    let mut c = n;
    for _ in 0..8 {
        c = if c & 1 != 0 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 };
    }
    c
}

/// The key name of a `v1.1` file: what follows the last `/` or `\`.
pub fn key_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Decrypted text starts like SDL: printable ASCII up to the first zero
/// with `{` first, and at least 12 bytes of it unless only zeros follow
/// (the last block of real files has stray bytes after the padding).
fn plausible(text: &[u8]) -> bool {
    let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
    let (t, rest) = text.split_at(end);
    !t.is_empty()
        && (t.len() >= 12 || rest.iter().all(|&b| b == 0))
        && t.iter().all(|&b| (0x20..0x7f).contains(&b) || matches!(b, b'\t' | b'\r' | b'\n'))
        && t.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{')
}

fn decrypt_with(seed: &KeySeed, h: u8, body: &[u8]) -> Vec<u8> {
    let aes = seed.aes(h);
    let mut out = body.to_vec();
    for b in out.chunks_exact_mut(16) {
        aes.decrypt_block(GenericArray::from_mut_slice(b));
    }
    out
}

/// The plain SDL text of a layer file `name` (`map.sav`, a path is cut to
/// its file name). A file without the magic is plain already (0x72efc0).
pub fn read_layer(seed: &KeySeed, name: &str, data: &[u8]) -> Result<Vec<u8>> {
    if !data.starts_with(MAGIC) {
        return Ok(cut(data.to_vec()));
    }
    if data.len() < 8 {
        bail!("short m2s header");
    }
    let ver = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    if ver >= u32::from_le_bytes(*b"w1.1") {
        bail!("save layer version {:?} is newer than the game reads", String::from_utf8_lossy(&data[4..8]));
    }
    let body = &data[8..];
    if body.len() % 16 != 0 {
        bail!("encrypted body of {} bytes is not whole blocks", body.len());
    }
    // v1.1 keys on the file name; v1.0 keyed on the whole path the game
    // opened, which a copy elsewhere does not have: try every hash byte.
    let h = (name_hash(key_name(name).as_bytes()) & 0xff) as u8;
    let first = |h: u8| decrypt_with(seed, h, &body[..body.len().min(64)]);
    if &data[4..8] == V11 && plausible(&first(h)) {
        return Ok(cut(decrypt_with(seed, h, body)));
    }
    for h in 0..=255u8 {
        if plausible(&first(h)) {
            return Ok(cut(decrypt_with(seed, h, body)));
        }
    }
    bail!("no key decrypts this layer (not a Majesty 2 save, or another key seed)")
}

/// Encrypt SDL text as the game writes a `v1.1` layer named `name`.
pub fn write_layer(seed: &KeySeed, name: &str, text: &[u8]) -> Vec<u8> {
    let h = (name_hash(key_name(name).as_bytes()) & 0xff) as u8;
    let aes = seed.aes(h);
    // The game's buffer, len + len % 16, then whole blocks (zeros where the
    // game encrypts whatever follows its buffer).
    let mut body = text.to_vec();
    body.resize((text.len() + text.len() % 16).div_ceil(16) * 16, 0);
    for b in body.chunks_exact_mut(16) {
        aes.encrypt_block(GenericArray::from_mut_slice(b));
    }
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(V11);
    out.extend_from_slice(&body);
    out
}

fn cut(mut v: Vec<u8>) -> Vec<u8> {
    if let Some(p) = v.iter().position(|&b| b == 0) {
        v.truncate(p);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hash bytes that decrypt the three layers of real saves.
    #[test]
    fn layer_hashes() {
        assert_eq!(name_hash(b"map.sav") & 0xff, 0xf0);
        assert_eq!(name_hash(b"mission.sav") & 0xff, 0xab);
        assert_eq!(name_hash(b"state.sav") & 0xff, 0x0a);
        assert_eq!(key_name("C:\\a\\save0/state.sav"), "state.sav");
    }

    #[test]
    fn zero_key_byte_is_x() {
        let s = KeySeed([0xff; 15]);
        assert_eq!(s.key_string(0), [0x58; 15]);
        assert_eq!(s.key_string(1), [1; 15]);
    }

    /// A made-up seed: write then read gives the text back, a v1.0 file
    /// (other key name) is found by trying the hash bytes, plain text
    /// passes, a newer version is refused.
    #[test]
    fn round_trip() {
        let seed = KeySeed(*b"not the game ky");
        let text = b"{\"quant_control\"\r\n\t{quant 109624}\r\n}\r\n";
        let f = write_layer(&seed, "map.sav", text);
        assert_eq!(&f[..8], b"m2s v1.1");
        // 38 bytes + 38 % 16 = 44, three blocks.
        assert_eq!(text.len(), 38);
        assert_eq!(f.len(), 8 + 48);
        assert_eq!(read_layer(&seed, "x/map.sav", &f).unwrap(), text);
        let mut v10 = write_layer(&seed, "some/other/path/map.sav", text);
        v10[4..8].copy_from_slice(V10);
        assert_eq!(read_layer(&seed, "map.sav", &v10).unwrap(), text);
        assert_eq!(read_layer(&seed, "map.sav", text).unwrap(), text);
        let mut w = f.clone();
        w[4..8].copy_from_slice(b"w1.1");
        assert!(read_layer(&seed, "map.sav", &w).is_err());
    }
}
