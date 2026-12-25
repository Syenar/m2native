//! The enGUIne resource registry: folders, skin, window registry, default
//! property values, templates, colours, textures, texture units, texture
//! sets and fonts. Everything is keyed by upper-case name, as the game
//! upper-cases names before every lookup (for example the font manager at
//! 0x7d5ae0 runs `toupper` over each name).

use std::collections::{BTreeMap, HashMap};

use m2_vfs::Vfs;

use crate::widget::Props;
use crate::xml::{self, Element};

/// Why the interface data could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum SkinError {
    #[error("{0}: {1}")]
    Vfs(String, m2_vfs::VfsError),
    #[error("{0}: {1}")]
    Xml(String, xml::XmlError),
    #[error("{0}: {1}")]
    Bad(String, String),
}

/// Folder roots from `folders.xml` (`Platform_PC/GUI`), VFS-normalized
/// with a trailing slash.
#[derive(Debug, Clone, Default)]
pub struct Folders {
    pub root: String,
    pub loc: String,
    pub textures: String,
    pub fonts: String,
    pub common: String,
}

/// A texture file and its sub-rectangle table (`textures.xml`, `fonts.xml`).
#[derive(Debug, Clone)]
pub struct TextureFile {
    pub tex_file: String,
    pub tuv_file: String,
}

/// Texture sub-rectangles (`.tuv`): `TUVTXT`, `TUVCOUNT n`, `TUVBASE w h`,
/// then one `x0 y0 x1 y1` line per entry, in pixels of the base size.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tuv {
    pub base: (f32, f32),
    pub rects: Vec<[f32; 4]>,
}

impl Tuv {
    pub fn parse(text: &str) -> Result<Tuv, String> {
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        if lines.next() != Some("TUVTXT") {
            return Err("missing TUVTXT".into());
        }
        let mut tuv = Tuv::default();
        let mut count = None;
        for line in lines {
            let mut f = line.split_whitespace();
            match f.next() {
                Some("TUVCOUNT") => count = f.next().and_then(|v| v.parse::<usize>().ok()),
                Some("TUVBASE") => {
                    let w = f.next().and_then(|v| v.parse().ok()).ok_or("bad TUVBASE")?;
                    let h = f.next().and_then(|v| v.parse().ok()).ok_or("bad TUVBASE")?;
                    tuv.base = (w, h);
                }
                Some(first) => {
                    let mut r = [0f32; 4];
                    r[0] = first.parse().map_err(|_| format!("bad tuv line {line:?}"))?;
                    for v in r.iter_mut().skip(1) {
                        *v = f.next().and_then(|v| v.parse().ok()).ok_or_else(|| format!("bad tuv line {line:?}"))?;
                    }
                    tuv.rects.push(r);
                }
                None => {}
            }
        }
        if let Some(n) = count {
            if n != tuv.rects.len() {
                return Err(format!("TUVCOUNT {n} but {} entries", tuv.rects.len()));
            }
        }
        if tuv.base.0 <= 0.0 || tuv.base.1 <= 0.0 {
            return Err("missing TUVBASE".into());
        }
        Ok(tuv)
    }
}

/// Mirroring of a texture unit or set cell (`MF_*`; TextureUnit::Draw at
/// 0x7982d0 swaps u for bit 1 and v for bit 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mirror {
    pub horizontal: bool,
    pub vertical: bool,
}

impl Mirror {
    fn parse(s: &str) -> Mirror {
        let s = s.to_ascii_uppercase();
        Mirror { horizontal: s.contains("HORIZONTAL") || s.contains("BOTH"), vertical: s.contains("VERTICAL") || s.contains("BOTH") }
    }
}

/// `texture_units.xml`: one rectangle of a texture.
#[derive(Debug, Clone)]
pub struct UnitDef {
    pub file: String,
    pub tuv: usize,
    pub mirror: Mirror,
    pub stretch: bool,
    pub filtering: bool,
}

/// A row or column of a texture set: fixed size, or a share of what the
/// fixed tracks leave over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    pub autosize: bool,
    pub coef: f32,
    pub size: i32,
}

/// How a set cell fills its area (TexturesSet draw at 0x799520: mode 0
/// stretches one quad, 1 repeats the rectangle at its own size and crops
/// the last copy, 2 repeats it mirroring every other copy).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellFill {
    Simple,
    Tiling,
    MirrorTiling,
}

#[derive(Debug, Clone)]
pub struct CellDef {
    /// Rectangle index; `None` (stored as -1) leaves the cell empty: the
    /// set builder (0x799520) flags such quads at +0x40 and the submit loop
    /// (0x799ea0) skips them.
    pub tuv: Option<usize>,
    pub mirror: Mirror,
    pub fill: CellFill,
    pub filtering: bool,
}

/// `texture_sets.xml`: a grid of cells drawn over a component (nine-slice
/// frames, bars, backgrounds).
#[derive(Debug, Clone)]
pub struct SetDef {
    pub file: String,
    pub rows: Vec<Track>,
    pub cols: Vec<Track>,
    pub cells: Vec<CellDef>,
}

impl SetDef {
    /// Split `total` pixels over the tracks: fixed tracks take their size,
    /// auto tracks share the rest by coefficient.
    /// Track sizes for a total (TexturesSet resize 0x797d70) [O]: every
    /// track starts at its own size (`i_height`/`i_width`); the total is at
    /// least their sum (the loader 0x79a470 keeps that sum as the minimum);
    /// then the autosize tracks in order take `round(min(coef, left) *
    /// free)` of what is over, `left` starting at 1.0 and dropping by each
    /// coefficient. Coefficients are not normalised, so an autosize track
    /// with coefficient 0 keeps its size (the sliders' `m2_scroll_hs_bar`,
    /// one 20 px row: the dark track behind every OptionsSlider).
    pub fn split(tracks: &[Track], total: f32) -> Vec<f32> {
        let sizes: i32 = tracks.iter().map(|t| t.size).sum();
        let free = (total as i32).max(sizes) - sizes;
        let mut left = 1.0f32;
        tracks
            .iter()
            .map(|t| {
                let mut v = t.size;
                if t.autosize && free != 0 {
                    let share = if t.coef <= left { t.coef } else { left };
                    v += (share * free as f32).round_ties_even() as i32;
                    left -= t.coef;
                }
                v as f32
            })
            .collect()
    }
}

/// `fonts.xml`: a bitmap font page and its glyph table.
#[derive(Debug, Clone)]
pub struct FontDef {
    pub file: TextureFile,
    pub baseline: f32,
}

/// What a texture name used in a layout refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureKind {
    Set,
    Unit,
    File,
}

/// The loaded registry.
#[derive(Debug, Clone, Default)]
pub struct Skin {
    pub folders: Folders,
    pub skin_name: String,
    /// `interface/enguine/skins/general/`
    pub skin_dir: String,
    pub windows_dir: String,
    pub templates_dir: String,
    /// Window name (upper case, without `s_`) to layout path, in registry order.
    pub windows: BTreeMap<String, String>,
    pub colors: HashMap<String, u32>,
    pub textures: HashMap<String, TextureFile>,
    pub units: HashMap<String, UnitDef>,
    pub sets: HashMap<String, SetDef>,
    pub fonts: HashMap<String, FontDef>,
    /// `DefaultPropertyValues.xml`: per component type (upper case).
    pub defaults: HashMap<String, Props>,
    /// `templates.xml`: template name (upper case) to its component element.
    pub templates: HashMap<String, Element>,
    /// Problems found while loading (bad colours, duplicate names...).
    pub warnings: Vec<String>,
}

/// Every copy of a file merged the way `FileSystem::XMLFileMerger`'s
/// generic merge (0x730330) does for the files in its table at 0x8c1b58
/// (`textures.xml` and `texture_units.xml` among them): the children of all
/// copies, in mount order, under one root.
fn read_merged(vfs: &Vfs, path: &str) -> Result<Element, SkinError> {
    let copies = vfs.read_merged(path).map_err(|e| SkinError::Vfs(path.into(), e))?;
    let mut root: Option<Element> = None;
    for d in copies {
        let e = xml::parse(&d).map_err(|e| SkinError::Xml(path.into(), e))?;
        match &mut root {
            None => root = Some(e),
            Some(r) => {
                r.attrs.extend(e.attrs);
                r.children.extend(e.children);
            }
        }
    }
    root.ok_or_else(|| SkinError::Bad(path.into(), "no copy".into()))
}

fn read_xml(vfs: &Vfs, path: &str) -> Result<Element, SkinError> {
    let data = vfs.read(path).map_err(|e| SkinError::Vfs(path.into(), e))?;
    xml::parse(&data).map_err(|e| SkinError::Xml(path.into(), e))
}

fn folder(s: &str) -> String {
    let mut f = m2_vfs::normalize(s.trim());
    if !f.is_empty() && !f.ends_with('/') {
        f.push('/');
    }
    f
}

/// `0xAARRGGBB` (any case, an extra `0x` tolerated) to ARGB.
pub fn parse_color(s: &str) -> Option<u32> {
    let mut t = s.trim();
    while let Some(r) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        t = r;
    }
    u32::from_str_radix(t, 16).ok()
}

impl Skin {
    /// Load everything the interface needs from the mounted install.
    pub fn load(vfs: &Vfs) -> Result<Skin, SkinError> {
        let mut warnings = Vec::new();
        let f = read_xml(vfs, "folders.xml")?;
        let gui = f.child("Platform_PC").and_then(|p| p.child("GUI")).ok_or_else(|| SkinError::Bad("folders.xml".into(), "no Platform_PC/GUI".into()))?;
        let get = |n: &str, d: &str| folder(gui.text_of(n).unwrap_or(d));
        let folders = Folders {
            root: get("s_rootPath", "/interface/enguine/"),
            loc: get("s_locPath", "/enguine/"),
            textures: get("s_texturesPath", "/interface/enguine/textures/"),
            fonts: get("s_fontsPath", "/interface/enguine/fonts/"),
            common: get("s_commonPath", "/interface/enguine/common/"),
        };
        let settings = read_xml(vfs, &format!("{}settings.xml", folders.root))?;
        let skin_name = settings.text_of("s_current_skin").unwrap_or("GENERAL").to_ascii_uppercase();
        let skins = read_xml(vfs, &format!("{}skins.xml", folders.root))?;
        let desc = skins.child(&skin_name).ok_or_else(|| SkinError::Bad("skins.xml".into(), format!("no skin {skin_name}")))?;
        let skin_dir = format!("{}{}", folders.root, folder(desc.text_of("s_folder").unwrap_or("SKINS/GENERAL/")));
        let windows_dir = format!("{skin_dir}{}", folder(desc.text_of("s_windows_dir").unwrap_or("WINDOWS/")));
        let templates_dir = format!("{skin_dir}{}", folder(desc.text_of("s_templates_dir").unwrap_or("TEMPLATES/")));
        let registry = m2_vfs::normalize(desc.text_of("s_windows_registry_filename").unwrap_or("WINDOWS.XML"));

        let mut windows = BTreeMap::new();
        let reg = read_xml(vfs, &format!("{skin_dir}{registry}"))?;
        for w in &reg.children {
            let name = w.name.strip_prefix("s_").unwrap_or(&w.name).to_ascii_uppercase();
            windows.insert(name, format!("{windows_dir}{}", m2_vfs::normalize(w.text.trim())));
        }

        let mut colors = HashMap::new();
        if let Ok(c) = read_xml(vfs, &format!("{}colors.xml", folders.common)) {
            for e in c.children_named("COLOR") {
                let (Some(n), Some(v)) = (e.attr("name"), e.attr("value")) else { continue };
                match parse_color(v) {
                    Some(v) => {
                        colors.insert(n.trim().to_ascii_uppercase(), v);
                    }
                    None => warnings.push(format!("colors.xml: {n} has bad value {v:?}")),
                }
            }
        }

        let mut textures = HashMap::new();
        let tex = read_merged(vfs, &format!("{}textures.xml", folders.root))?;
        for t in tex.children_named("texture") {
            if let Some(n) = t.text_of("s_name") {
                textures.insert(n.to_ascii_uppercase(), TextureFile { tex_file: t.text_of("s_tex_file").unwrap_or("").into(), tuv_file: t.text_of("s_tuv_file").unwrap_or("").into() });
            }
        }

        let mut units = HashMap::new();
        let tu = read_merged(vfs, &format!("{}texture_units.xml", folders.root))?;
        for t in tu.children_named("Texture") {
            let Some(n) = t.text_of("s_name") else { continue };
            units.insert(
                n.to_ascii_uppercase(),
                UnitDef {
                    file: t.text_of("s_file").unwrap_or("").to_ascii_uppercase(),
                    tuv: t.text_of("i_tuv").and_then(|v| v.parse().ok()).unwrap_or(0),
                    mirror: Mirror::parse(t.text_of("s_mirror").unwrap_or("")),
                    stretch: t.text_of("b_stretch").is_some_and(|v| v.eq_ignore_ascii_case("true")),
                    filtering: t.text_of("b_filtering").is_some_and(|v| v.eq_ignore_ascii_case("true")),
                },
            );
        }

        let mut sets = HashMap::new();
        let ts = read_xml(vfs, &format!("{}texture_sets.xml", folders.root))?;
        for t in ts.children_named("Texture") {
            let Some(n) = t.text_of("s_name") else { continue };
            let track = |e: &Element, size: &str| Track {
                autosize: e.text_of("b_autosize").is_some_and(|v| v.eq_ignore_ascii_case("true")),
                coef: e.text_of("f_autocoef").and_then(|v| v.parse().ok()).unwrap_or(0.0),
                size: e.text_of(size).and_then(|v| v.parse().ok()).unwrap_or(0),
            };
            let st = t.child("Structure");
            let rows: Vec<Track> = st.map(|s| s.children_named("Row").map(|r| track(r, "i_height")).collect()).unwrap_or_default();
            let cols: Vec<Track> = st.map(|s| s.children_named("Column").map(|c| track(c, "i_width")).collect()).unwrap_or_default();
            let cells: Vec<CellDef> = t
                .child("Cells")
                .map(|c| {
                    c.children_named("Cell")
                        .map(|c| CellDef {
                            tuv: c.text_of("i_tuv").and_then(|v| v.parse::<i64>().ok()).and_then(|v| usize::try_from(v).ok()),
                            mirror: Mirror::parse(c.text_of("s_mirror").unwrap_or("")),
                            fill: match c.text_of("s_stretch").unwrap_or("").to_ascii_uppercase().as_str() {
                                "STM_TILING" => CellFill::Tiling,
                                "STM_MIRROR_TILING" | "STM_TILING_MIRROR" => CellFill::MirrorTiling,
                                _ => CellFill::Simple,
                            },
                            filtering: c.text_of("b_filtering").is_some_and(|v| v.eq_ignore_ascii_case("true")),
                        })
                        .collect()
                })
                .unwrap_or_default();
            if cells.len() != rows.len() * cols.len() {
                warnings.push(format!("texture set {n}: {} cells for {}x{} grid", cells.len(), rows.len(), cols.len()));
            }
            sets.insert(n.to_ascii_uppercase(), SetDef { file: t.text_of("s_file").unwrap_or("").to_ascii_uppercase(), rows, cols, cells });
        }

        let mut fonts = HashMap::new();
        let fx = read_xml(vfs, &format!("{}fonts.xml", folders.root))?;
        for t in fx.children_named("texture") {
            let Some(n) = t.text_of("s_name") else { continue };
            fonts.insert(
                n.to_ascii_uppercase(),
                FontDef {
                    file: TextureFile { tex_file: t.text_of("s_tex_file").unwrap_or("").into(), tuv_file: t.text_of("s_tuv_file").unwrap_or("").into() },
                    baseline: t.text_of("f_baseline").and_then(|v| v.parse().ok()).unwrap_or(0.0),
                },
            );
        }

        let mut defaults = HashMap::new();
        if let Ok(d) = read_xml(vfs, &format!("{skin_dir}defaultpropertyvalues.xml")) {
            for t in &d.children {
                defaults.insert(t.name.to_ascii_uppercase(), Props::from_element(t));
            }
        }

        let mut templates = HashMap::new();
        if let Ok(t) = read_xml(vfs, &format!("{templates_dir}templates.xml")) {
            for tpl in &t.children {
                if let Some(comp) = tpl.children.iter().find(|c| c.name.chars().next().is_some_and(|ch| ch.is_ascii_uppercase())) {
                    templates.insert(tpl.name.to_ascii_uppercase(), comp.clone());
                }
            }
        }

        Ok(Skin { folders, skin_name, skin_dir, windows_dir, templates_dir, windows, colors, textures, units, sets, fonts, defaults, templates, warnings })
    }

    /// VFS path of an interface file named relative to the GUI root
    /// (`textures\x.dds`, `Fonts\x.tuv`): the localized folder first, then
    /// the root folder, as the localized install keeps fonts and a few
    /// textures under `/enguine/`.
    pub fn resolve(&self, vfs: &Vfs, rel: &str) -> Option<String> {
        let rel = m2_vfs::normalize(rel);
        [&self.folders.loc, &self.folders.root].iter().map(|base| format!("{base}{rel}")).find(|p| vfs.exists(p))
    }

    /// Colour by name or literal `0xAARRGGBB`; empty means white.
    pub fn color(&self, name: &str) -> Option<u32> {
        let n = name.trim();
        if n.is_empty() {
            return Some(0xFFFF_FFFF);
        }
        self.colors.get(&n.to_ascii_uppercase()).copied().or_else(|| parse_color(n))
    }

    /// What a texture name refers to: a set, a unit, or a whole texture.
    pub fn texture_kind(&self, name: &str) -> Option<TextureKind> {
        let n = name.trim().to_ascii_uppercase();
        if self.sets.contains_key(&n) {
            Some(TextureKind::Set)
        } else if self.units.contains_key(&n) {
            Some(TextureKind::Unit)
        } else if self.textures.contains_key(&n) {
            Some(TextureKind::File)
        } else {
            None
        }
    }

    /// Layout path of a window by registry name (`MENU_MAIN`).
    pub fn window_path(&self, name: &str) -> Option<&str> {
        self.windows.get(&name.trim().to_ascii_uppercase()).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_tracks_resize_like_0x797d70() {
        let t = |autosize, coef, size| Track { autosize, coef, size };
        // The slider bar: one autosize row, coefficient 0, 20 px.
        assert_eq!(SetDef::split(&[t(true, 0.0, 20)], 20.0), vec![20.0]);
        assert_eq!(SetDef::split(&[t(true, 0.0, 20)], 8.0), vec![20.0]);
        // Fixed edges and a filling middle.
        assert_eq!(SetDef::split(&[t(false, 0.0, 10), t(true, 1.0, 0), t(false, 0.0, 10)], 100.0), vec![10.0, 80.0, 10.0]);
        // Coefficients are shares of what is over, not normalised.
        assert_eq!(SetDef::split(&[t(true, 0.3, 10), t(true, 0.3, 10)], 120.0), vec![40.0, 40.0]);
        // The running share is capped at what is left.
        assert_eq!(SetDef::split(&[t(true, 0.8, 0), t(true, 0.8, 0)], 100.0), vec![80.0, 20.0]);
    }

    #[test]
    fn tuv_parses() {
        let t = Tuv::parse("TUVTXT\r\nTUVCOUNT 2\r\nTUVBASE 256 128\r\n6\t3\t10\t20\r\n1 2 3 4\r\n").unwrap();
        assert_eq!(t.base, (256.0, 128.0));
        assert_eq!(t.rects, vec![[6.0, 3.0, 10.0, 20.0], [1.0, 2.0, 3.0, 4.0]]);
        assert!(Tuv::parse("TUVTXT\nTUVCOUNT 3\nTUVBASE 1 1\n1 2 3 4\n").is_err());
    }

    #[test]
    fn tracks_split() {
        let t = [Track { autosize: false, coef: 0.0, size: 31 }, Track { autosize: true, coef: 1.0, size: 0 }, Track { autosize: false, coef: 0.0, size: 31 }];
        assert_eq!(SetDef::split(&t, 240.0), vec![31.0, 178.0, 31.0]);
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("0xFFd0ffff"), Some(0xFFD0FFFF));
        assert_eq!(parse_color("0x0x330060C8"), Some(0x330060C8));
        assert_eq!(parse_color("WHITE"), None);
    }
}
