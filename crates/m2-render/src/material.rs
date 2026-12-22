//! `.material` libraries: SDL nodes `{CLASS "name" {key value}...}`, read
//! the way the material classes of render.dll load them.
//!
//! Every class inherits the base keys of xRender::xMaterial::eMaterial
//! (LoadLocal 0x1001a3e0): `diffuse` (texture slot 0), `blend`, `alpharef`,
//! `luminosity`, `luminosity_glow` and `no_lighting`. The classes add:
//!
//! | class | keys | vtable |
//! |---|---|---|
//! | `blend` (terrain) | `diffuse1` (slot 1) | 0x10065edc |
//! | `multiply` | `diffuse1`, `modulate2x` | |
//! | `morph` | `diffuse1` | |
//! | `bump` | `bump` (normal map), `specular` (mask), `color`, `bumpiness` | 0x10065fbc |
//! | `envmap` | `envmap` (cube), `mask`, `amount` | 0x100660ac |
//! | `water` | `simple`, `environment`, `bumpvolume`, `color`, `specularpower`, `period`, `reflectionmin/max/power`, `fakereflection` | 0x100674a4 |
//! | `sky` (scene.dll) | base keys only | 0x1012268c |
//!
//! Keys match case-insensitively (shipped data writes `bumpVolume`).

use m2_sdl::{Node, Value};
use m2_vfs::Vfs;
use std::collections::HashMap;

/// eBlendMode (enum table render.dll 0x10065b08), stored in bits 13..15 of
/// the material flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Blend {
    #[default]
    None,
    TestEqual,
    Test,
    Blend,
    Add,
    Sub,
    Mod2x,
    /// An unknown name stores 7, for which SetupBlend changes no state.
    Invalid,
}

impl Blend {
    pub fn parse(s: &str) -> Blend {
        match s.to_ascii_lowercase().as_str() {
            "none" => Blend::None,
            "test_equal" => Blend::TestEqual,
            "test" => Blend::Test,
            "blend" => Blend::Blend,
            "add" => Blend::Add,
            "sub" => Blend::Sub,
            "mod2x" => Blend::Mod2x,
            _ => Blend::Invalid,
        }
    }

    /// `ADD` and `MOD2X` are never lit and get black haze
    /// (eMaterial::NoLighting 0x10001580, eHaze::On 0x1004ba30).
    pub fn unlit(self) -> bool {
        matches!(self, Blend::Add | Blend::Mod2x)
    }

    /// Modes from `BLEND` on go to the alpha layer when a view names none
    /// (ePolyMesh::Render, ePrimitive::Insert).
    pub fn is_blended(self) -> bool {
        matches!(self, Blend::Blend | Blend::Add | Blend::Sub | Blend::Mod2x)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Class {
    Simple,
    /// Terrain: two textures mixed by vertex alpha (eTwoTextureBlendMaterial).
    Blend,
    Multiply,
    Morph,
    VertexColor,
    Bump,
    EnvMap,
    Water,
    Sky,
    Other(String),
}

impl Class {
    fn parse(s: &str) -> Class {
        match s.to_ascii_lowercase().as_str() {
            "simple" => Class::Simple,
            "blend" => Class::Blend,
            "multiply" => Class::Multiply,
            "morph" => Class::Morph,
            "vertex_color" => Class::VertexColor,
            "bump" => Class::Bump,
            "envmap" => Class::EnvMap,
            "water" => Class::Water,
            "sky" => Class::Sky,
            other => Class::Other(other.to_owned()),
        }
    }
}

/// One material with every key the original reads, defaults filled in as
/// the class constructors set them.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub name: String,
    pub class: Class,
    /// Slot 0 (`diffuse`; for water the `simple` texture).
    pub diffuse: Option<String>,
    /// Slot 1 of blend/multiply/morph.
    pub diffuse1: Option<String>,
    /// Bump: the normal map (slot 1, sampler s3).
    pub bump: Option<String>,
    /// Bump: the specular mask (slot 2, sampler s4).
    pub specular: Option<String>,
    /// Envmap `envmap` / water `environment`: a cube map. Without one the
    /// material uses the global environment (the preset's sky cube).
    pub envmap: Option<String>,
    /// Envmap reflection mask (slot 2).
    pub mask: Option<String>,
    /// Water: the 3D normal volume (slot 2, sampler s3).
    pub bumpvolume: Option<String>,
    pub blend: Blend,
    /// Alpha test reference, 0..255 (default 127).
    pub alpharef: u8,
    /// 0xAARRGGBB, default black.
    pub luminosity: u32,
    pub luminosity_glow: bool,
    pub no_lighting: bool,
    /// Water colour (default DGREEN 0xff007f00) or bump specular colour
    /// with gloss in alpha (default 0).
    pub color: u32,
    /// Envmap amount (default 1).
    pub amount: f32,
    /// Bump strength (default 1, negative becomes 0).
    pub bumpiness: f32,
    pub specular_power: f32,
    /// Water animation period in seconds (default 2).
    pub period: f32,
    pub reflection_min: f32,
    pub reflection_max: f32,
    pub reflection_power: f32,
    pub fake_reflection: bool,
    /// Multiply: `modulate2x`.
    pub modulate2x: bool,
}

impl Material {
    fn new(name: &str, class: Class) -> Self {
        let water = class == Class::Water;
        Material {
            name: name.to_owned(),
            class,
            diffuse: None,
            diffuse1: None,
            bump: None,
            specular: None,
            envmap: None,
            mask: None,
            bumpvolume: None,
            blend: Blend::None,
            alpharef: 127,
            luminosity: 0xff00_0000,
            luminosity_glow: false,
            no_lighting: false,
            color: if water { 0xff00_7f00 } else { 0 },
            amount: 1.0,
            bumpiness: 1.0,
            specular_power: 0.0,
            period: 2.0,
            reflection_min: 0.01,
            reflection_max: 1.0,
            reflection_power: 2.0,
            fake_reflection: false,
            modulate2x: false,
        }
    }

    /// Parse one `{CLASS "name" ...}` node.
    pub fn parse(node: &Node) -> Option<Material> {
        let name = node.value(0)?.as_str()?;
        Material::parse_as(&node.name, name, node)
    }

    /// Parse the keys of `node` as a material of class `class`: the inline
    /// `{material CLASS {diffuse ..} ..}` of a sprite (xSprite::Load
    /// render.dll 0x10012c50).
    pub fn parse_as(class: &str, name: &str, node: &Node) -> Option<Material> {
        let mut m = Material::new(name, Class::parse(class));
        for c in node.children() {
            let key = c.name.to_ascii_lowercase();
            let text = || c.value(0).and_then(Value::as_str).map(str::to_owned);
            let num = || c.value(0).and_then(Value::as_f64).map(|v| v as f32);
            match (key.as_str(), &m.class) {
                ("diffuse", _) => m.diffuse = text(),
                ("blend", _) => m.blend = c.value(0).and_then(Value::as_str).map_or(Blend::Invalid, Blend::parse),
                ("alpharef", _) => m.alpharef = num().unwrap_or(127.0).clamp(0.0, 255.0) as u8,
                ("luminosity", _) => m.luminosity = parse_color(c).unwrap_or(m.luminosity),
                ("luminosity_glow", _) => m.luminosity_glow = flag(c),
                ("no_lighting", _) => m.no_lighting = flag(c),
                ("diffuse1", Class::Blend | Class::Multiply | Class::Morph) => m.diffuse1 = text(),
                ("modulate2x" | "mod2x", Class::Multiply) => m.modulate2x = flag(c),
                ("bump", Class::Bump) => m.bump = text(),
                ("specular", Class::Bump) => m.specular = text(),
                ("color", Class::Bump) => {
                    // An alpha (gloss) of 0 is stored as 1 (bump LoadLocal 0x1001e420).
                    let v = parse_color(c).unwrap_or(0);
                    m.color = if v >> 24 == 0 { v | 0x0100_0000 } else { v };
                }
                ("bumpiness", Class::Bump) => m.bumpiness = num().unwrap_or(1.0).max(0.0),
                ("envmap", Class::EnvMap) | ("environment", Class::Water) => m.envmap = text(),
                ("mask", Class::EnvMap) => m.mask = text(),
                ("amount", Class::EnvMap) => m.amount = num().unwrap_or(1.0),
                ("simple", Class::Water) => m.diffuse = text(),
                ("bumpvolume", Class::Water) => m.bumpvolume = text(),
                ("color", Class::Water) => m.color = parse_color(c).unwrap_or(m.color),
                ("specularpower", Class::Water) => m.specular_power = num().unwrap_or(0.0),
                ("period", Class::Water) => m.period = num().unwrap_or(2.0),
                ("reflectionmin", Class::Water) => m.reflection_min = num().unwrap_or(0.01),
                ("reflectionmax", Class::Water) => m.reflection_max = num().unwrap_or(1.0),
                ("reflectionpower", Class::Water) => m.reflection_power = num().unwrap_or(2.0),
                ("fakereflection", Class::Water) => m.fake_reflection = flag(c),
                _ => {}
            }
        }
        Some(m)
    }

    /// Lit by the sun: not `no_lighting` and not an ADD/MOD2X material.
    pub fn lit(&self) -> bool {
        !self.no_lighting && !self.blend.unlit()
    }
}

/// `{flag}` or `{flag 0|1}`.
fn flag(c: &Node) -> bool {
    match c.value(0) {
        None => true,
        Some(v) => v.as_f64().map_or(true, |x| x != 0.0),
    }
}

/// Named colours of base.dll xColors (0x1001e210...), 0xAARRGGBB.
pub fn named_color(name: &str) -> Option<u32> {
    Some(match name.to_ascii_lowercase().as_str() {
        "black" => 0xff00_0000,
        "dblue" => 0xff00_007f,
        "dred" => 0xff7f_0000,
        "dgreen" => 0xff00_7f00,
        "dcyan" => 0xff00_7f7f,
        "dmagenta" => 0xff7f_007f,
        "dyellow" => 0xff7f_7f00,
        "dgray" | "dgrey" => 0xff3f_3f3f,
        "gray" | "grey" => 0xff7f_7f7f,
        "blue" => 0xff00_00ff,
        "red" => 0xffff_0000,
        "green" => 0xff00_ff00,
        "cyan" => 0xff00_ffff,
        "magenta" => 0xffff_00ff,
        "yellow" => 0xffff_ff00,
        "white" => 0xffff_ffff,
        "rgb_black" => 0x0000_0000,
        _ => return None,
    })
}

/// An eRGBAColor value: `0xAARRGGBB`, a colour word, or `"r g b [a]"`
/// (quoted or as separate numbers).
pub fn parse_color(c: &Node) -> Option<u32> {
    let vals: Vec<&Value> = c.values().collect();
    match vals.as_slice() {
        [Value::Int(v)] => Some(*v as u32),
        [Value::Word(w)] => named_color(w),
        [Value::Str(s)] => {
            if let Some(n) = named_color(s) {
                return Some(n);
            }
            let parts: Vec<u32> = s.split_whitespace().filter_map(|p| p.parse::<f64>().ok()).map(|v| v.clamp(0.0, 255.0) as u32).collect();
            rgba_parts(&parts)
        }
        many if many.len() >= 3 => {
            let parts: Vec<u32> = many.iter().filter_map(|v| v.as_f64()).map(|v| v.clamp(0.0, 255.0) as u32).collect();
            rgba_parts(&parts)
        }
        _ => None,
    }
}

fn rgba_parts(p: &[u32]) -> Option<u32> {
    match *p {
        [r, g, b] => Some(0xff00_0000 | r << 16 | g << 8 | b),
        [r, g, b, a, ..] => Some(a << 24 | r << 16 | g << 8 | b),
        _ => None,
    }
}

/// 0xAARRGGBB to RGBA floats in 0..1.
pub fn rgba(c: u32) -> [f32; 4] {
    [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, (c >> 24) as f32 / 255.0]
}

/// The materials of one `.material` library.
#[derive(Clone, Debug, Default)]
pub struct Library(pub Vec<Material>);

impl Library {
    pub fn parse(data: &[u8]) -> Library {
        let Ok(doc) = m2_sdl::parse(data) else { return Library::default() };
        Library(doc.nodes().filter_map(Material::parse).collect())
    }

    /// The library in folder `dir` (`dir/.material`), cached per folder.
    pub fn load(vfs: &Vfs, dir: &str) -> Library {
        thread_local! {
            static CACHE: std::cell::RefCell<HashMap<String, Library>> = Default::default();
        }
        if let Some(l) = CACHE.with(|c| c.borrow().get(dir).cloned()) {
            return l;
        }
        let l = vfs.read(&format!("{dir}/.material")).map(|d| Library::parse(&d)).unwrap_or_default();
        CACHE.with(|c| c.borrow_mut().insert(dir.to_owned(), l.clone()));
        l
    }

    /// Material by name, matched case-insensitively as LoadFromLibrary
    /// (render.dll 0x1001a7b0) does.
    pub fn get(&self, name: &str) -> Option<&Material> {
        self.0.iter().find(|m| m.name.eq_ignore_ascii_case(name))
    }
}

/// Resolve a material texture path to a `.dds` resource: `$/x` is the
/// default bitmap folder `texture/common/` (eTexture::Load render.dll
/// 0x100322b0), `/x` is absolute, anything else is relative to `dir`.
pub fn texture_path(path: &str, dir: &str) -> String {
    let base = if let Some(rest) = path.strip_prefix("$/") {
        format!("texture/common/{rest}")
    } else if let Some(abs) = path.strip_prefix('/') {
        abs.to_owned()
    } else if dir.is_empty() {
        path.to_owned()
    } else {
        format!("{dir}/{path}")
    };
    let n = m2_vfs::normalize(&base);
    if n.ends_with(".dds") {
        n
    } else {
        format!("{n}.dds")
    }
}

/// Tally of every `.material` file of the install: classes, blend modes,
/// and files that do not parse.
pub struct Report {
    pub files: usize,
    pub failed: Vec<String>,
    pub classes: std::collections::BTreeMap<String, usize>,
    pub blends: std::collections::BTreeMap<String, usize>,
}

pub fn check_install(vfs: &Vfs) -> Report {
    let mut r = Report { files: 0, failed: Vec::new(), classes: Default::default(), blends: Default::default() };
    for n in vfs.names().into_iter().filter(|n| n.ends_with(".material")) {
        r.files += 1;
        let Ok(data) = vfs.read(&n) else {
            r.failed.push(n.to_owned());
            continue;
        };
        let Ok(doc) = m2_sdl::parse(&data) else {
            r.failed.push(n.to_owned());
            continue;
        };
        for node in doc.nodes() {
            match Material::parse(node) {
                Some(m) => {
                    *r.classes.entry(format!("{:?}", m.class)).or_default() += 1;
                    *r.blends.entry(format!("{:?}", m.blend)).or_default() += 1;
                }
                None => r.failed.push(format!("{n}: {}", node.name)),
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_classes_and_defaults() {
        let lib = Library::parse(
            b"{blend \"mtl_000\" {diffuse \"grass\"} {diffuse1 \"sand\"}}\n\
              {water \"w\" {color 0xDB2A2F33} {period 1} {simple \"$/water/water3\"} {bumpVolume \"$/water/nwave02\"} {blend blend}}\n\
              {simple \"s\" {diffuse \"x\"} {blend TEST} {alpharef 5} {luminosity gray}}\n\
              {bump \"b\" {diffuse \"d\"} {color \"229 229 229 25\"}}",
        );
        let b = lib.get("MTL_000").unwrap();
        assert_eq!((b.class.clone(), b.diffuse1.as_deref()), (Class::Blend, Some("sand")));
        let w = lib.get("w").unwrap();
        assert_eq!((w.color, w.period, w.reflection_min, w.blend), (0xDB2A2F33, 1.0, 0.01, Blend::Blend));
        assert_eq!(w.bumpvolume.as_deref(), Some("$/water/nwave02"));
        let s = lib.get("s").unwrap();
        assert_eq!((s.blend, s.alpharef, s.luminosity), (Blend::Test, 5, 0xff7f7f7f));
        assert_eq!(lib.get("b").unwrap().color, 0x19e5e5e5);
        assert_eq!(texture_path("$/water/water3", "x"), "texture/common/water/water3.dds");
        assert_eq!(texture_path("tex", "entity/a"), "entity/a/tex.dds");
    }
}
