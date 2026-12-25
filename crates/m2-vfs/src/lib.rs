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

/// One entry in the mount table. `point` is the folder the mount appears
/// under, normalized with a trailing `/` (empty for the root).
#[derive(Debug)]
pub enum Mount {
    Pak { archive: ZipArchive, point: String },
    Folder { root: PathBuf, point: String, files: Vec<String> },
    Skipped { path: PathBuf, reason: String },
}

impl Mount {
    pub fn label(&self) -> String {
        let at = |p: &str| if p.is_empty() { "/".to_owned() } else { format!("/{p}") };
        match self {
            Mount::Pak { archive, point } => format!(
                "{} at {}{}",
                archive.path().display(),
                at(point),
                if archive.is_encrypted() { " (decrypted)" } else { "" }
            ),
            Mount::Folder { root, point, .. } => format!("{} (folder) at {}", root.display(), at(point)),
            Mount::Skipped { path, reason } => format!("{} (skipped: {reason})", path.display()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Loc {
    mount: usize,
    entry: usize,
}

/// The mounted file system. Later mounts override earlier ones.
pub struct Vfs {
    install: PathBuf,
    mounts: Vec<Mount>,
    index: HashMap<String, Loc>,
    keys: Result<KeyTable, String>,
    edition: Edition,
    /// The `FolderType` each mount was made with (parallel to `mounts`).
    folder_types: Vec<u32>,
    /// The `FolderType` the next mounts get.
    folder_type: u32,
}

/// One edition row from the table in Majesty2.exe (0x8c0c98): the launcher's
/// choice of base game or one expansion.
struct EditionDirs {
    name: &'static str,
    resource: &'static str,
    localization: &'static str,
}

fn edition_dirs(n: u8) -> Option<EditionDirs> {
    Some(match n {
        1 => EditionDirs { name: "expansion_1", resource: "resource.expansion_1", localization: "localization.expansion_1" },
        2 => EditionDirs { name: "expansion_2", resource: "resource.expansion_2", localization: "localization.expansion_2" },
        3 => EditionDirs { name: "expansion_3", resource: "resource.expansion_3", localization: "localization.expansion_3" },
        _ => return None,
    })
}

/// Folders of `resource.mod` that the game mounts over the data, in order.
const MOD_FOLDERS: [&str; 10] =
    ["entity", "localization", "interface", "gameData", "music", "properties", "set", "sound", "texture", "video"];

fn point(p: &str) -> String {
    let n = normalize(p);
    if n.is_empty() || n.ends_with('/') {
        n
    } else {
        n + "/"
    }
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

    /// Mount a player's install for an edition, in the game's own order.
    ///
    /// Traced with REA in Majesty2.exe `FileSystem::MountResources`, which
    /// calls `MountDefault` (MountConfig.cpp) and then `MountExpansion` for the
    /// chosen edition only. `X_patch.pak` is mounted right after `X.pak`, and
    /// a mounted folder also mounts the paks inside it. Later mounts win, as
    /// they must for the patch paks to take effect. See `docs/formats.md`.
    /// The edition mounted (the game's current edition, 0x729b00).
    pub fn edition(&self) -> Edition {
        self.edition
    }

    pub fn mount_install(install: &Path, edition: Edition) -> Result<Self, VfsError> {
        let install = Self::find_install(install)?;
        let keys = KeyTable::load(&install.join("Majesty2.exe")).map_err(|e| e.to_string());
        let mut vfs = Vfs { install: install.clone(), mounts: Vec::new(), index: HashMap::new(), keys, edition, folder_types: Vec::new(), folder_type: 0 };
        let loc = "localization";

        // FileSystem::MountDefault
        vfs.mount_pak("resource.std/resource.std.pak", "");
        vfs.mount_pak("resource.editor/resource.editor.pak", "");
        vfs.mount_pak_with_patch(&format!("{loc}/texts/texts.pak"), "");
        vfs.mount_folder(&format!("{loc}/texts/video"), "video");
        vfs.mount_folder(&format!("{loc}/texts/enGUIne"), "enGUIne");
        vfs.mount_pak_with_patch("resource/resource.pak", "");
        vfs.mount_folder("resource/video", "video");
        vfs.mount_folder("resource/gameData/smp", "gameData/smp");
        vfs.mount_folder(&format!("{loc}/sound/2d"), "music");
        vfs.mount_folder(&format!("{loc}/sound/3d"), "sound");
        for f in MOD_FOLDERS {
            vfs.mount_folder(&format!("resource.mod/{f}"), f);
        }
        vfs.mount_folder("user_maps", "map/Single_missions");
        // 0x72bbc0 mounts the four DLC paks with FolderType 4..7.
        for n in 1..=4 {
            vfs.folder_type = 3 + n;
            vfs.mount_pak(&format!("resource/resource_pp_0{n}.pak"), "");
        }
        vfs.folder_type = 0;

        // FileSystem::MountExpansion, for the chosen edition only.
        if let Edition::Expansion(n) = edition {
            if let Some(ed) = edition_dirs(n) {
                let (res, l10n) = (ed.resource, ed.localization);
                // 0x72dd50: the two paks (and their patches) and the two
                // sound folders get the edition (0x729b00 +0) as their
                // FolderType, the video and enGUIne folders 0.
                vfs.folder_type = n as u32;
                vfs.mount_pak_with_patch(&format!("{l10n}/texts/texts.{}.pak", ed.name), "");
                vfs.mount_pak_with_patch(&format!("{res}/{res}.pak"), "");
                vfs.folder_type = 0;
                vfs.mount_folder(&format!("{res}/video"), "video");
                vfs.mount_folder(&format!("{l10n}/texts/video"), "video");
                vfs.mount_folder(&format!("{l10n}/texts/enGUIne"), "enGUIne");
                vfs.folder_type = n as u32;
                vfs.mount_folder(&format!("{l10n}/sound/2d"), "music");
                vfs.mount_folder(&format!("{l10n}/sound/3d"), "sound");
                vfs.folder_type = 0;
            }
        }
        Ok(vfs)
    }

    /// `FUN_0072b950`: mount `X.pak`, then `X_patch.pak` if present.
    fn mount_pak_with_patch(&mut self, rel: &str, at: &str) {
        self.mount_pak(rel, at);
        if let Some(stem) = rel.strip_suffix(".pak") {
            self.mount_pak(&format!("{stem}_patch.pak"), at);
        }
    }

    fn mount_pak(&mut self, rel: &str, at: &str) {
        let path = self.install.join(rel);
        if path.is_file() {
            self.mount_pak_path(path, at);
        }
    }

    fn mount_pak_path(&mut self, path: PathBuf, at: &str) {
        let opened = match &mut self.keys {
            Ok(k) => k.open(&path).and_then(|src| ZipArchive::from_source(&path, src)),
            Err(e) => match pak_kind(&path) {
                Ok(PakKind::Zip) => ZipArchive::open(&path),
                Ok(PakKind::Encrypted(_)) => Err(VfsError::Format(path.clone(), e.clone())),
                Err(e) => Err(e),
            },
        };
        match opened {
            Ok(archive) => self.push(Mount::Pak { archive, point: point(at) }),
            Err(e) => self.push(Mount::Skipped { path, reason: e.to_string() }),
        }
    }

    /// Mount a folder: the paks directly inside it (in name order), then its
    /// loose files.
    fn mount_folder(&mut self, rel: &str, at: &str) {
        let root = self.install.join(rel);
        if !root.is_dir() {
            return;
        }
        let mut paks: Vec<PathBuf> = std::fs::read_dir(&root)
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        paks.retain(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pak")));
        paks.sort();
        for p in paks {
            self.mount_pak_path(p, at);
        }
        let mut stack = vec![root.clone()];
        let mut files = Vec::new();
        while let Some(d) = stack.pop() {
            if let Ok(rd) = std::fs::read_dir(&d) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pak")) && p.parent() == Some(&root) {
                        // already mounted as an archive
                    } else if let Ok(rel) = p.strip_prefix(&root) {
                        files.push(rel.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
        }
        if !files.is_empty() {
            files.sort();
            self.push(Mount::Folder { root, point: point(at), files });
        }
    }

    fn push(&mut self, m: Mount) {
        let mi = self.mounts.len();
        self.folder_types.push(self.folder_type);
        match &m {
            Mount::Pak { archive, point } => {
                for (ei, e) in archive.entries().iter().enumerate() {
                    if !e.is_dir() {
                        self.index.insert(format!("{point}{}", normalize(&e.name)), Loc { mount: mi, entry: ei });
                    }
                }
            }
            Mount::Folder { point, files, .. } => {
                for (ei, f) in files.iter().enumerate() {
                    self.index.insert(format!("{point}{}", normalize(f)), Loc { mount: mi, entry: ei });
                }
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

    /// Every mounted copy of a resource, in mount order (the last one is what
    /// [`Vfs::read`] returns). The game merges some data tables across copies
    /// (`FileSystem::XMLFileMerger`) instead of taking the last.
    pub fn read_all(&self, name: &str) -> Result<Vec<Vec<u8>>, VfsError> {
        let key = normalize(name);
        let mut out = Vec::new();
        for m in &self.mounts {
            match m {
                Mount::Pak { archive, point } => {
                    if let Some(e) = archive.entries().iter().find(|e| !e.is_dir() && format!("{point}{}", normalize(&e.name)) == key) {
                        out.push(archive.read(e)?);
                    }
                }
                Mount::Folder { root, point, files } => {
                    if let Some(f) = files.iter().find(|f| format!("{point}{}", normalize(f)) == key) {
                        let p = root.join(f);
                        out.push(std::fs::read(&p).map_err(|e| VfsError::io(&p, e))?);
                    }
                }
                Mount::Skipped { .. } => {}
            }
        }
        if out.is_empty() {
            return Err(VfsError::NotFound(name.to_owned()));
        }
        Ok(out)
    }

    /// The copies of a resource that the game's repository merges, in
    /// mount order: for a name in `FileSystem::XMLFileMerger`'s table
    /// (0x8c1b58), a copy from a mount with FolderType 0 replaces whatever
    /// was there and a copy from any other mount is merged into it (io.dll
    /// `xRepository` 0x10012250 asks each registered merger's NeedFileMerge,
    /// exe 0x7309c0, with the mount's FolderType, which merges only when it
    /// is not 0). MountDefault (0x72bc60) mounts every pak and folder with
    /// FolderType 0 (resource.pak and resource_patch.pak through 0x72b950
    /// with EBX 0) except the DLC paks (4..7, through 0x72bbc0);
    /// MountExpansion (0x72dd50) gives its paks and sound folders the
    /// edition number [O]. So `resource_patch.pak`'s copy replaces
    /// `resource.pak`'s: the base game's spell table is the patch's 19
    /// spells, then pp_01's 4 and pp_03's 2 [R s2-28620: the 25 records of
    /// the table at 0xac0ce0, without resource.pak's
    /// magic_kiss_of_helia_spell]. For the merged tables only; other files
    /// are last-wins ([`Vfs::read`]).
    pub fn read_merged(&self, name: &str) -> Result<Vec<Vec<u8>>, VfsError> {
        let key = normalize(name);
        let mut out = Vec::new();
        for (m, &ft) in self.mounts.iter().zip(&self.folder_types) {
            let data = match m {
                Mount::Pak { archive, point } => match archive.entries().iter().find(|e| !e.is_dir() && format!("{point}{}", normalize(&e.name)) == key) {
                    Some(e) => archive.read(e)?,
                    None => continue,
                },
                Mount::Folder { root, point, files } => match files.iter().find(|f| format!("{point}{}", normalize(f)) == key) {
                    Some(f) => {
                        let p = root.join(f);
                        std::fs::read(&p).map_err(|e| VfsError::io(&p, e))?
                    }
                    None => continue,
                },
                Mount::Skipped { .. } => continue,
            };
            if ft == 0 {
                out.clear();
            }
            out.push(data);
        }
        if out.is_empty() {
            return Err(VfsError::NotFound(name.to_owned()));
        }
        Ok(out)
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>, VfsError> {
        let key = normalize(name);
        let loc = *self.index.get(&key).ok_or_else(|| VfsError::NotFound(name.to_owned()))?;
        match &self.mounts[loc.mount] {
            Mount::Pak { archive, .. } => archive.read(&archive.entries()[loc.entry]),
            Mount::Folder { root, files, .. } => {
                let p = root.join(&files[loc.entry]);
                std::fs::read(&p).map_err(|e| VfsError::io(&p, e))
            }
            Mount::Skipped { path, .. } => Err(VfsError::Encrypted(path.clone())),
        }
    }
}
