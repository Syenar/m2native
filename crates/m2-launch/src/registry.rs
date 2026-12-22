//! Windows registry access behind a small trait, so discovery can be tested with a fake.
//!
//! [`system`] returns the real registry on Windows (a few advapi32 calls, declared here)
//! and [`NoRegistry`] elsewhere. Keys are always opened in the 64-bit view, and callers
//! name `WOW6432Node` explicitly where 32-bit programs (Steam, GOG Galaxy, most game
//! installers) keep their keys; on 32-bit Windows the flag is ignored and the
//! `WOW6432Node` paths simply do not exist.
//!
//! The writer functions ([`set_user_string`], [`delete_user_tree`]) are only used by
//! `m2launch register-links` / `unregister-links`, never by tests.

use std::collections::BTreeMap;

/// A registry root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Hive {
    /// `HKEY_CURRENT_USER`
    CurrentUser,
    /// `HKEY_LOCAL_MACHINE`
    LocalMachine,
}

/// Read access to the registry. Key paths use `\` and are case-insensitive, as in the
/// real registry.
pub trait Registry: Send + Sync {
    /// A string value (`REG_SZ`, or `REG_EXPAND_SZ` with variables expanded). An empty
    /// `name` is the key's default value.
    fn value(&self, hive: Hive, key: &str, name: &str) -> Option<String>;
    /// The names of the direct subkeys of `key`.
    fn subkeys(&self, hive: Hive, key: &str) -> Vec<String>;
}

/// A registry with nothing in it (macOS, Linux, and tests that don't need one).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoRegistry;

impl Registry for NoRegistry {
    fn value(&self, _: Hive, _: &str, _: &str) -> Option<String> {
        None
    }
    fn subkeys(&self, _: Hive, _: &str) -> Vec<String> {
        Vec::new()
    }
}

/// An in-memory registry for tests. Key paths and value names are case-insensitive.
#[derive(Clone, Debug, Default)]
pub struct MemRegistry {
    /// (hive, lowercased normalized path) -> (path as given, values by lowercased name)
    keys: BTreeMap<(Hive, String), (String, BTreeMap<String, String>)>,
}

fn norm_key(key: &str) -> String {
    key.split(['\\', '/']).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\\")
}

impl MemRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create `key` (and its parents) and set a string value on it.
    pub fn set(&mut self, hive: Hive, key: &str, name: &str, value: &str) -> &mut Self {
        self.add_key(hive, key);
        let k = norm_key(key);
        if let Some((_, values)) = self.keys.get_mut(&(hive, k.to_lowercase())) {
            values.insert(name.to_lowercase(), value.to_string());
        }
        self
    }

    /// Create `key` and its parents with no values.
    pub fn add_key(&mut self, hive: Hive, key: &str) -> &mut Self {
        let k = norm_key(key);
        let parts: Vec<&str> = k.split('\\').filter(|s| !s.is_empty()).collect();
        for n in 1..=parts.len() {
            let p = parts[..n].join("\\");
            self.keys.entry((hive, p.to_lowercase())).or_insert_with(|| (p.clone(), BTreeMap::new()));
        }
        self
    }
}

impl Registry for MemRegistry {
    fn value(&self, hive: Hive, key: &str, name: &str) -> Option<String> {
        let (_, values) = self.keys.get(&(hive, norm_key(key).to_lowercase()))?;
        values.get(&name.to_lowercase()).cloned()
    }

    fn subkeys(&self, hive: Hive, key: &str) -> Vec<String> {
        let parent = norm_key(key).to_lowercase();
        let depth = if parent.is_empty() { 0 } else { parent.split('\\').count() };
        self.keys
            .iter()
            .filter(|((h, k), _)| {
                *h == hive
                    && k.split('\\').count() == depth + 1
                    && (parent.is_empty() || (k.starts_with(&parent) && k.as_bytes().get(parent.len()) == Some(&b'\\')))
            })
            .filter_map(|(_, (orig, _))| orig.rsplit('\\').next().map(str::to_string))
            .collect()
    }
}

/// The registry of this machine: the real one on Windows, [`NoRegistry`] elsewhere.
pub fn system() -> Box<dyn Registry> {
    #[cfg(windows)]
    {
        Box::new(win::WinRegistry)
    }
    #[cfg(not(windows))]
    {
        Box::new(NoRegistry)
    }
}

/// Set a `REG_SZ` value under `HKEY_CURRENT_USER`, creating the key.
#[cfg(windows)]
pub fn set_user_string(key: &str, name: &str, value: &str) -> std::io::Result<()> {
    win::set_string(key, name, value)
}

/// Delete a key and everything under it from `HKEY_CURRENT_USER`. A missing key is not
/// an error.
#[cfg(windows)]
pub fn delete_user_tree(key: &str) -> std::io::Result<()> {
    win::delete_tree(key)
}

#[cfg(windows)]
pub use win::WinRegistry;

#[cfg(windows)]
mod win {
    use super::{Hive, Registry};
    use std::io;
    use std::ptr::{null, null_mut};

    // Predefined keys are sign-extended 32-bit values.
    type Hkey = isize;
    const HKEY_CURRENT_USER: Hkey = 0x8000_0001u32 as i32 as isize;
    const HKEY_LOCAL_MACHINE: Hkey = 0x8000_0002u32 as i32 as isize;

    const KEY_READ: u32 = 0x2_0019;
    const KEY_WRITE: u32 = 0x2_0006;
    const KEY_WOW64_64KEY: u32 = 0x0100;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;
    const ERROR_SUCCESS: i32 = 0;
    const ERROR_FILE_NOT_FOUND: i32 = 2;
    const ERROR_MORE_DATA: i32 = 234;
    const ERROR_NO_MORE_ITEMS: i32 = 259;
    /// Longest value we read (bytes); paths and names are far shorter.
    const MAX_VALUE: u32 = 1 << 20;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(key: Hkey, sub: *const u16, options: u32, sam: u32, result: *mut Hkey) -> i32;
        fn RegEnumKeyExW(
            key: Hkey,
            index: u32,
            name: *mut u16,
            name_len: *mut u32,
            reserved: *mut u32,
            class: *mut u16,
            class_len: *mut u32,
            last_write: *mut u64,
        ) -> i32;
        fn RegQueryValueExW(key: Hkey, name: *const u16, reserved: *mut u32, kind: *mut u32, data: *mut u8, len: *mut u32) -> i32;
        fn RegCloseKey(key: Hkey) -> i32;
        fn RegCreateKeyExW(
            key: Hkey,
            sub: *const u16,
            reserved: u32,
            class: *mut u16,
            options: u32,
            sam: u32,
            security: *const u8,
            result: *mut Hkey,
            disposition: *mut u32,
        ) -> i32;
        fn RegSetValueExW(key: Hkey, name: *const u16, reserved: u32, kind: u32, data: *const u8, len: u32) -> i32;
        fn RegDeleteTreeW(key: Hkey, sub: *const u16) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn ExpandEnvironmentStringsW(src: *const u16, dst: *mut u16, size: u32) -> u32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn root(h: Hive) -> Hkey {
        match h {
            Hive::CurrentUser => HKEY_CURRENT_USER,
            Hive::LocalMachine => HKEY_LOCAL_MACHINE,
        }
    }

    /// An open key, closed on drop.
    struct Key(Hkey);

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: the handle came from RegOpenKeyExW/RegCreateKeyExW and is closed once.
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn open(hive: Hive, key: &str, sam: u32) -> Option<Key> {
        let sub = wide(key.trim_matches('\\'));
        let mut h: Hkey = 0;
        // SAFETY: valid NUL-terminated string and out pointer.
        let r = unsafe { RegOpenKeyExW(root(hive), sub.as_ptr(), 0, sam | KEY_WOW64_64KEY, &mut h) };
        (r == ERROR_SUCCESS).then_some(Key(h))
    }

    fn from_wide(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    fn expand(s: &str) -> String {
        let src = wide(s);
        let mut size = 1024u32;
        for _ in 0..4 {
            let mut dst = vec![0u16; size as usize];
            // SAFETY: dst has `size` elements.
            let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), dst.as_mut_ptr(), size) };
            if n == 0 {
                break;
            }
            if n <= size {
                return from_wide(&dst);
            }
            if n > MAX_VALUE {
                break;
            }
            size = n;
        }
        s.to_string()
    }

    /// The real registry.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct WinRegistry;

    impl Registry for WinRegistry {
        fn value(&self, hive: Hive, key: &str, name: &str) -> Option<String> {
            let k = open(hive, key, KEY_READ)?;
            let wname = wide(name);
            let mut kind = 0u32;
            let mut len = 0u32;
            // SAFETY: size query with a null data pointer.
            let r = unsafe { RegQueryValueExW(k.0, wname.as_ptr(), null_mut(), &mut kind, null_mut(), &mut len) };
            if r != ERROR_SUCCESS || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
                return None;
            }
            for _ in 0..4 {
                if len > MAX_VALUE {
                    return None;
                }
                // Room for a missing terminator.
                let mut buf = vec![0u16; len as usize / 2 + 2];
                let mut got = (buf.len() * 2) as u32;
                // SAFETY: buf holds `got` bytes.
                let r = unsafe { RegQueryValueExW(k.0, wname.as_ptr(), null_mut(), &mut kind, buf.as_mut_ptr().cast(), &mut got) };
                if r == ERROR_MORE_DATA {
                    len = got;
                    continue;
                }
                if r != ERROR_SUCCESS || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
                    return None;
                }
                let s = from_wide(&buf[..(got as usize / 2).min(buf.len())]);
                return Some(if kind == REG_EXPAND_SZ { expand(&s) } else { s });
            }
            None
        }

        fn subkeys(&self, hive: Hive, key: &str) -> Vec<String> {
            let Some(k) = open(hive, key, KEY_READ) else { return Vec::new() };
            let mut out = Vec::new();
            for i in 0..100_000u32 {
                // Key names are at most 255 characters.
                let mut buf = [0u16; 256];
                let mut n = buf.len() as u32;
                // SAFETY: buf holds n characters; the optional outputs are null.
                let r = unsafe { RegEnumKeyExW(k.0, i, buf.as_mut_ptr(), &mut n, null_mut(), null_mut(), null_mut(), null_mut()) };
                match r {
                    ERROR_SUCCESS => out.push(String::from_utf16_lossy(&buf[..(n as usize).min(buf.len())])),
                    // A name too long for any registry key: skip it.
                    ERROR_MORE_DATA => continue,
                    ERROR_NO_MORE_ITEMS => break,
                    // Access denied or the key went away while listing.
                    _ => break,
                }
            }
            out
        }
    }

    pub fn set_string(key: &str, name: &str, value: &str) -> io::Result<()> {
        let sub = wide(key.trim_matches('\\'));
        let mut h: Hkey = 0;
        // SAFETY: valid strings and out pointers; class and security are optional.
        let r = unsafe {
            RegCreateKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, null_mut(), 0, KEY_WRITE | KEY_WOW64_64KEY, null(), &mut h, null_mut())
        };
        if r != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(r));
        }
        let k = Key(h);
        let wname = wide(name);
        let data = wide(value);
        // SAFETY: data is a NUL-terminated UTF-16 string of data.len() * 2 bytes.
        let r = unsafe { RegSetValueExW(k.0, wname.as_ptr(), 0, REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) };
        if r != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(r));
        }
        Ok(())
    }

    pub fn delete_tree(key: &str) -> io::Result<()> {
        let sub = wide(key.trim_matches('\\'));
        // SAFETY: valid NUL-terminated string.
        let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, sub.as_ptr()) };
        match r {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            e => Err(io::Error::from_raw_os_error(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mem_registry_is_case_insensitive() {
        let mut r = MemRegistry::new();
        r.set(Hive::LocalMachine, r"SOFTWARE\WOW6432Node\GOG.com\Games\1207658919", "gameName", "Majesty 2");
        r.set(Hive::LocalMachine, r"SOFTWARE\WOW6432Node\GOG.com\Games\1207658920", "PATH", r"C:\x");
        assert_eq!(r.value(Hive::LocalMachine, r"software\wow6432node\gog.com\games\1207658919", "GAMENAME").as_deref(), Some("Majesty 2"));
        assert_eq!(r.value(Hive::LocalMachine, r"SOFTWARE\WOW6432Node\GOG.com\Games\1207658920", "path").as_deref(), Some(r"C:\x"));
        assert_eq!(r.value(Hive::CurrentUser, r"SOFTWARE\WOW6432Node\GOG.com\Games\1207658919", "gameName"), None);
        let mut subs = r.subkeys(Hive::LocalMachine, r"SOFTWARE\WOW6432Node\GOG.com\Games\");
        subs.sort();
        assert_eq!(subs, ["1207658919", "1207658920"]);
        assert_eq!(r.subkeys(Hive::LocalMachine, r"SOFTWARE\WOW6432Node"), ["GOG.com"]);
        assert!(r.subkeys(Hive::LocalMachine, r"SOFTWARE\WOW6432Node\GOG.co").is_empty());
        assert_eq!(r.subkeys(Hive::LocalMachine, ""), ["SOFTWARE"]);
        assert!(NoRegistry.subkeys(Hive::LocalMachine, "SOFTWARE").is_empty());
    }

    #[test]
    fn default_value_has_empty_name() {
        let mut r = MemRegistry::new();
        r.set(Hive::CurrentUser, r"Software\Classes\m2native", "", "URL:m2native");
        assert_eq!(r.value(Hive::CurrentUser, r"Software\Classes\m2native", "").as_deref(), Some("URL:m2native"));
    }
}
