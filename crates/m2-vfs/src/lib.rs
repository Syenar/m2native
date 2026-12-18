//! Virtual file system over a Majesty 2 install.
//!
//! The game resolves resource names such as `/entity/buildings/castle/castle.def`
//! against an ordered list of mounts: `.pak` archives and loose folders. A later
//! mount overrides an earlier one. Names are case-insensitive and use `/`.
//!
//! Nothing here ships or copies game data: every byte is read from the
//! player's own install at run time.
//!
//! Pak archives are ZIP files, stored either plain or encrypted (the
//! expansion, DLC, text and patch paks). Encrypted paks are decrypted on the
//! fly with keys derived from the player's own Majesty2.exe; see [`crypt`]
//! and `docs/formats.md`.

pub mod crypt;
mod zip;

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

pub use crypt::KeyTable;
pub use zip::{ZipArchive, ZipEntry};

#[derive(Debug, thiserror::Error)]
pub enum VfsError {
    #[error("{0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error("{0}: {1}")]
    Format(PathBuf, String),
    #[error("{0}: encrypted pak, but no key table was loaded")]
    Encrypted(PathBuf),
    #[error("resource not found: {0}")]
    NotFound(String),
    #[error("no Majesty2.exe found in {0}")]
    NotAnInstall(PathBuf),
}

impl VfsError {
    fn io(p: &Path, e: std::io::Error) -> Self {
        VfsError::Io(p.to_owned(), e)
    }
}

/// The kind of a `.pak` file, from its first two bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PakKind {
    /// An ordinary ZIP archive.
    Zip,
    /// Rijndael-encrypted; the u16 is the key check word stored in the file.
    Encrypted(u16),
}

pub fn pak_kind(path: &Path) -> Result<PakKind, VfsError> {
    let mut f = File::open(path).map_err(|e| VfsError::io(path, e))?;
    let mut w = [0u8; 2];
    f.read_exact(&mut w).map_err(|e| VfsError::io(path, e))?;
    Ok(if &w == b"PK" { PakKind::Zip } else { PakKind::Encrypted(u16::from_le_bytes(w)) })
}

/// Normalize a resource name to the VFS key form: lowercase, `/`, no leading `/`.
pub fn normalize(name: &str) -> String {
    name.trim_start_matches(['/', '\\']).replace('\\', "/").to_ascii_lowercase()
}

/// Which content set to mount, matching the game's launcher choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    Base,
    Expansion(u8),
}

#[derive(Debug)]
pub enum Mount {
    Pak { archive: ZipArchive },
    Folder { root: PathBuf },
    Skipped { path: PathBuf, reason: String },
}

impl Mount {
    pub fn label(&self) -> String {
        match self {
            Mount::Pak { archive } => format!(
                "{}{}",
                archive.path().display(),
                if archive.is_encrypted() { " (decrypted)" } else { "" }
            ),
            Mount::Folder { root } => format!("{} (folder)", root.display()),
            Mount::Skipped { path, reason } => format!("{} (skipped: {reason})", path.display()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Loc {
    mount: usize,
    entry: usize,
}

/// The mounted file system.
pub struct Vfs {
    install: PathBuf,
    mounts: Vec<Mount>,
    index: HashMap<String, Loc>,
    folder_files: Vec<(usize, Vec<String>)>,
}

/// Mount order for the resource tree, earliest first (later overrides).
///
/// Provisional: inferred from file names (base, then patch, then DLC packs,
/// then localization). The exact order and override rules live in io.dll
/// `xRepository` and the Majesty2.exe launcher; confirming them is part of
/// milestone M1b in `docs/MILESTONES.md`.
fn resource_paks(edition: Edition) -> Vec<&'static str> {
    let mut v = vec![
        "resource.std/resource.std.pak",
        "resource/resource.pak",
        "resource/resource_patch.pak",
        "resource/resource_pp_01.pak",
        "resource/resource_pp_02.pak",
        "resource/resource_pp_03.pak",
        "resource/resource_pp_04.pak",
        "localization/texts/texts.pak",
        "localization/sound/2d/2d.pak",
        "localization/sound/2d/2d_patch.pak",
        "localization/sound/3d/3d.pak",
        "localization/sound/3d/3d_patch.pak",
    ];
    if let Edition::Expansion(n) = edition {
        for p in [
            ["resource.expansion_1/resource.expansion_1.pak", "localization.expansion_1/texts/texts.expansion_1.pak", "localization.expansion_1/sound/2d/2d.expansion_1.pak", "localization.expansion_1/sound/3d/3d.expansion_1.pak"],
            ["resource.expansion_2/resource.expansion_2.pak", "localization.expansion_2/texts/texts.expansion_2.pak", "localization.expansion_2/sound/2d/2d.expansion_2.pak", "localization.expansion_2/sound/3d/3d.expansion_2.pak"],
            ["resource.expansion_3/resource.expansion_3.pak", "localization.expansion_3/texts/texts.expansion_3.pak", "localization.expansion_3/sound/2d/2d.expansion_3.pak", "localization.expansion_3/sound/3d/3d.expansion_3.pak"],
        ]
        .into_iter()
        .take(n as usize)
        {
            v.extend(p);
        }
    }
    v
}

impl Vfs {
    /// Find the install folder: the given path or a parent that holds Majesty2.exe.
    pub fn find_install(start: &Path) -> Result<PathBuf, VfsError> {
        let mut p = Some(start);
        while let Some(d) = p {
            if d.join("Majesty2.exe").is_file() {
                return Ok(d.to_owned());
            }
            p = d.parent();
        }
        Err(VfsError::NotAnInstall(start.to_owned()))
    }

    /// Mount a player's install for an edition.
    ///
    /// Keys for encrypted paks come from the install's own Majesty2.exe. If
    /// that table cannot be read, plain paks still mount and encrypted ones
    /// are listed as skipped.
    pub fn mount_install(install: &Path, edition: Edition) -> Result<Self, VfsError> {
        let install = Self::find_install(install)?;
        let mut vfs = Vfs { install: install.clone(), mounts: Vec::new(), index: HashMap::new(), folder_files: Vec::new() };
        let mut keys = KeyTable::load(&install.join("Majesty2.exe"));
        for rel in resource_paks(edition) {
            let path = install.join(rel);
            if !path.is_file() {
                continue;
            }
            let opened = match &mut keys {
                Ok(k) => k.open(&path).and_then(|src| ZipArchive::from_source(&path, src)),
                Err(e) => match pak_kind(&path)? {
                    PakKind::Zip => ZipArchive::open(&path),
                    PakKind::Encrypted(_) => Err(VfsError::Format(path.clone(), e.to_string())),
                },
            };
            match opened {
                Ok(archive) => vfs.push(Mount::Pak { archive }),
                Err(e) => vfs.push(Mount::Skipped { path, reason: e.to_string() }),
            }
        }
        let modfolder = install.join("resource.mod");
        if modfolder.is_dir() {
            vfs.push(Mount::Folder { root: modfolder });
        }
        Ok(vfs)
    }

    fn push(&mut self, m: Mount) {
        let mi = self.mounts.len();
        match &m {
            Mount::Pak { archive } => {
                for (ei, e) in archive.entries().iter().enumerate() {
                    if !e.is_dir() {
                        self.index.insert(normalize(&e.name), Loc { mount: mi, entry: ei });
                    }
                }
            }
            Mount::Folder { root } => {
                let mut stack = vec![root.clone()];
                let mut files = Vec::new();
                while let Some(d) = stack.pop() {
                    if let Ok(rd) = std::fs::read_dir(&d) {
                        for e in rd.flatten() {
                            let p = e.path();
                            if p.is_dir() {
                                stack.push(p);
                            } else if let Ok(rel) = p.strip_prefix(root) {
                                files.push(rel.to_string_lossy().into_owned());
                            }
                        }
                    }
                }
                files.sort();
                for (ei, f) in files.iter().enumerate() {
                    self.index.insert(normalize(f), Loc { mount: mi, entry: ei });
                }
                self.folder_files.push((mi, files));
            }
            Mount::Skipped { .. } => {}
        }
        self.mounts.push(m);
    }

    pub fn install(&self) -> &Path {
        &self.install
    }

    pub fn mounts(&self) -> &[Mount] {
        &self.mounts
    }

    /// All resource names, normalized and sorted.
    pub fn names(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.index.keys().map(|s| s.as_str()).collect();
        v.sort_unstable();
        v
    }

    pub fn exists(&self, name: &str) -> bool {
        self.index.contains_key(&normalize(name))
    }

    /// Which mount provides a resource.
    pub fn provider(&self, name: &str) -> Option<&Mount> {
        self.index.get(&normalize(name)).map(|l| &self.mounts[l.mount])
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>, VfsError> {
        let key = normalize(name);
        let loc = *self.index.get(&key).ok_or_else(|| VfsError::NotFound(name.to_owned()))?;
        match &self.mounts[loc.mount] {
            Mount::Pak { archive } => archive.read(&archive.entries()[loc.entry]),
            Mount::Folder { root } => {
                let files = &self
                    .folder_files
                    .iter()
                    .find(|(m, _)| *m == loc.mount)
                    .expect("folder mount indexed")
                    .1;
                let p = root.join(&files[loc.entry]);
                std::fs::read(&p).map_err(|e| VfsError::io(&p, e))
            }
            Mount::Skipped { path, .. } => Err(VfsError::Encrypted(path.clone())),
        }
    }
}
