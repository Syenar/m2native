//! Map instances and model skeletons, traced with REA in scene.dll.
//!
//! * Entity placement: `xEntity::eEntity::LoadLocal` (0x1000b2d0) and
//!   `StoreLocal` (0x10009db0, entity_serialize.cpp).
//! * Skeleton bones: `xBone::eBone::LoadLocal` (0x10018da0, bone.cpp).
//!
//! A map folder holds `map` (static scenery) and `<name>.mi` (the mission's
//! entities). Both are SDL lists of `{entity "def" ID ...}` nodes followed by
//! `{link CHILD {PARENT "bone"}}` nodes that attach an entity to a bone of
//! another one.

use m2_sdl::{Node, Value};

pub mod pieces;

/// A 3x4 matrix in the game's layout: three rotation rows, then the
/// translation row. Points are row vectors: `p' = p * R + T`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix34 {
    pub rows: [[f32; 3]; 3],
    pub pos: [f32; 3],
}

impl Matrix34 {
    pub const IDENTITY: Matrix34 = Matrix34 { rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], pos: [0.0; 3] };

    pub fn transform(&self, p: [f32; 3]) -> [f32; 3] {
        let r = &self.rows;
        let mut o = self.pos;
        for (k, v) in o.iter_mut().enumerate() {
            *v += p[0] * r[0][k] + p[1] * r[1][k] + p[2] * r[2][k];
        }
        o
    }

    pub fn rotate(&self, v: [f32; 3]) -> [f32; 3] {
        let r = &self.rows;
        [0, 1, 2].map(|k| v[0] * r[0][k] + v[1] * r[1][k] + v[2] * r[2][k])
    }

    /// Rotation rows from a quaternion (x, y, z, w), as `.anm` keys store it;
    /// matches the `.mdl` bind pose rows for the same bone.
    pub fn from_quat(q: [f32; 4], pos: [f32; 3]) -> Matrix34 {
        let [x, y, z, w] = q;
        Matrix34 {
            rows: [
                [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
                [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
                [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
            ],
            pos,
        }
    }

    pub fn inverse(&self) -> Matrix34 {
        let m = &self.rows;
        let c = |a: usize, b: usize, d: usize, e: usize| m[a][b] * m[d][e] - m[a][e] * m[d][b];
        let det = m[0][0] * c(1, 1, 2, 2) - m[0][1] * c(1, 0, 2, 2) + m[0][2] * c(1, 0, 2, 1);
        let k = if det.abs() > 1e-12 { 1.0 / det } else { 0.0 };
        let rows = [
            [c(1, 1, 2, 2) * k, -c(0, 1, 2, 2) * k, c(0, 1, 1, 2) * k],
            [-c(1, 0, 2, 2) * k, c(0, 0, 2, 2) * k, -c(0, 0, 1, 2) * k],
            [c(1, 0, 2, 1) * k, -c(0, 0, 2, 1) * k, c(0, 0, 1, 1) * k],
        ];
        let inv = Matrix34 { rows, pos: [0.0; 3] };
        let p = inv.rotate(self.pos);
        Matrix34 { rows, pos: p.map(|v| -v) }
    }

    /// `self` applied first, then `parent` (row-vector order).
    pub fn then(&self, parent: &Matrix34) -> Matrix34 {
        Matrix34 { rows: self.rows.map(|row| parent.rotate(row)), pos: parent.transform(self.pos) }
    }
}

fn floats(node: &Node) -> Vec<f32> {
    node.values().filter_map(Value::as_f64).map(|f| f as f32).collect()
}

/// One bone of a `.mdl` skeleton.
#[derive(Debug, Clone)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    /// Local matrix (`orientation`, `position` or `matrix34`).
    pub local: Matrix34,
    /// Meshes drawn on this bone (`{view poly "name"}`) with their `lod`.
    pub views: Vec<(String, u32)>,
}

#[derive(Debug, Clone, Default)]
pub struct Skeleton {
    pub bones: Vec<Bone>,
}

impl Skeleton {
    /// Parse the `{skeleton ...}` node of a `.mdl` file.
    pub fn parse(doc: &m2_sdl::Document) -> Skeleton {
        let mut s = Skeleton::default();
        if let Some(sk) = doc.nodes().find(|n| n.name.eq_ignore_ascii_case("skeleton")) {
            for b in sk.children().filter(|n| n.name.eq_ignore_ascii_case("bone")) {
                s.add(b, None);
            }
        }
        s
    }

    fn add(&mut self, node: &Node, parent: Option<usize>) {
        // `{bone "name" ...}` or `{bone TYPE "name" ...}`.
        let name = node.values().filter_map(|v| match v {
            Value::Str(s) => Some(s.clone()),
            _ => None,
        });
        let name = name.last().unwrap_or_default();
        let mut local = Matrix34::IDENTITY;
        let mut views = Vec::new();
        for c in node.children() {
            match c.name.to_ascii_lowercase().as_str() {
                "orientation" => {
                    let f = floats(c);
                    if f.len() >= 9 {
                        local.rows = [[f[0], f[1], f[2]], [f[3], f[4], f[5]], [f[6], f[7], f[8]]];
                    }
                }
                "position" => {
                    let f = floats(c);
                    if f.len() >= 3 {
                        local.pos = [f[0], f[1], f[2]];
                    }
                }
                "matrix34" => {
                    let f = floats(c);
                    if f.len() >= 12 {
                        local.rows = [[f[0], f[1], f[2]], [f[3], f[4], f[5]], [f[6], f[7], f[8]]];
                        local.pos = [f[9], f[10], f[11]];
                    }
                }
                "view" => {
                    if let Some(mesh) = c.values().find_map(|v| match v {
                        Value::Str(s) => Some(s.clone()),
                        _ => None,
                    }) {
                        let lod = c.child("lod").and_then(|l| l.value(0)).and_then(Value::as_i64).unwrap_or(0);
                        views.push((mesh, lod as u32));
                    }
                }
                _ => {}
            }
        }
        let me = self.bones.len();
        self.bones.push(Bone { name, parent, local, views });
        for c in node.children().filter(|n| n.name.eq_ignore_ascii_case("bone")) {
            self.add(c, Some(me));
        }
    }

    /// Model-space matrix of every bone.
    pub fn world(&self) -> Vec<Matrix34> {
        self.world_with(&self.bones.iter().map(|b| b.local).collect::<Vec<_>>())
    }

    /// Model-space matrices for the given bone-local matrices (a pose).
    pub fn world_with(&self, locals: &[Matrix34]) -> Vec<Matrix34> {
        let mut out: Vec<Matrix34> = Vec::with_capacity(self.bones.len());
        for (b, l) in self.bones.iter().zip(locals) {
            let m = match b.parent {
                Some(p) => l.then(&out[p]),
                None => *l,
            };
            out.push(m);
        }
        out
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name.eq_ignore_ascii_case(name))
    }
}

/// One `{entity ...}` of a map. `constrain` is how it is held to the land
/// (a 3-bit field of the entity flags, named by the game's enum).
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    /// Definition name, also the name of its folder under `entity/`.
    pub def: String,
    pub id: Option<i64>,
    /// x, y from `position`.
    pub xy: Option<[f32; 2]>,
    /// Explicit height (third `position` value; the game sets a flag when present).
    pub z: Option<f32>,
    /// `xform` angles in degrees: `zl`, `y`, `zw` (composed by `Matrix33::Compose`).
    pub angles: [f32; 3],
    pub scale: f32,
    /// The map gave `scale` (in `xform` or alone). Otherwise the entity keeps
    /// its def's `{xform scale S}`: eEntity::LoadIt (scene.dll 0x10002730)
    /// keeps the scale at +0x60 apart from the angles and sets it only for a
    /// `scale` key, so a map `xform` with angles alone leaves the def's scale.
    pub scale_given: bool,
    pub constrain: Option<String>,
    pub player: Option<i64>,
    /// `{"upgrades" {currentupgrade N}}` of a building.
    pub upgrade: Option<i64>,
    /// `{"upgrades" {max_upgrade N}}`: the entity's own upgrade cap
    /// (Upgrades +0x210, read first by 0x53bb40), e.g. 0 on
    /// 12_tradepost's castle.
    pub max_upgrade: Option<i64>,
    /// `{"health" {value_new {current V}}}`: stored only below the maximum (store 0x56ced0).
    pub health_current: Option<f32>,
    /// `{"health" {value_new {max M}}}`: stored when it differs from the def's.
    pub health_max: Option<f32>,
    /// A `{"buildground"}` entity (the editor's "m2dummy" left by a
    /// building's ground flattening) with its own `{"zones" {area
    /// "build_area" {obb2 {center} {extent} {axis}}}}`: center x, y, extent
    /// x, y, axis x, y.
    pub build_ground: Option<[f32; 6]>,
}

impl Entity {
    /// Placement matrix, with `ground` as the height when none is given.
    /// Angles compose as rotation about local z, then y, then world z
    /// (provisional: only `zl` and `scale` occur in shipped maps).
    pub fn matrix(&self, ground: f32) -> Matrix34 {
        let [x, y] = self.xy.unwrap_or([0.0; 2]);
        let rz = |deg: f32| {
            let (s, c) = deg.to_radians().sin_cos();
            Matrix34 { rows: [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]], pos: [0.0; 3] }
        };
        let ry = |deg: f32| {
            let (s, c) = deg.to_radians().sin_cos();
            Matrix34 { rows: [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]], pos: [0.0; 3] }
        };
        let k = self.scale;
        let scale = Matrix34 { rows: [[k, 0.0, 0.0], [0.0, k, 0.0], [0.0, 0.0, k]], pos: [0.0; 3] };
        let mut m = scale.then(&rz(self.angles[0])).then(&ry(self.angles[1])).then(&rz(self.angles[2]));
        m.pos = [x, y, self.z.unwrap_or(ground)];
        m
    }
}

/// `{link CHILD {PARENT "bone"}}`
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub child: i64,
    pub parent: i64,
    pub bone: String,
}

/// `{extenders ID {"buildingpiece" {built 1} {ownerbuilding OWNER} {placename "bone"}}}`:
/// a part of a building (see [`pieces`]). Only keys that differ from the
/// piece's def are stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub id: i64,
    pub owner: Option<i64>,
    pub place: String,
    pub keys: pieces::PieceKeys,
}

/// `{extenders ID {"building" ...}}`: what a map stores of a Building
/// extender that decides its pieces (loader 0x548100, store 0x543280).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuildingRecord {
    /// `in_build` (+0x74): under construction or being upgraded, so reaching
    /// 100 % health completes it (0x544420).
    pub in_build: bool,
    /// `lastupdatedhealthpercent` (+0xc0): the health percent when the
    /// building was last updated. The first building quant (0x546400)
    /// replaces it with the current percent.
    pub last_percent: Option<f32>,
    /// `onepiecebuildhealthpercentprice` (+0xc4): health percent per piece
    /// built, negative until the next rise computes it (0x547a30).
    pub price: f32,
}

#[derive(Debug, Clone, Default)]
pub struct Instances {
    pub entities: Vec<Entity>,
    pub links: Vec<Link>,
    pub pieces: Vec<Piece>,
    /// Stored Building extenders by entity id.
    pub buildings: std::collections::HashMap<i64, BuildingRecord>,
}

impl Instances {
    pub fn parse(doc: &m2_sdl::Document) -> Instances {
        let mut out = Instances::default();
        for n in doc.nodes() {
            if n.name.eq_ignore_ascii_case("entity") {
                out.entities.push(parse_entity(n));
            } else if n.name.eq_ignore_ascii_case("extenders") {
                let Some(id) = n.value(0).and_then(Value::as_i64) else { continue };
                if let Some(b) = n.child("building") {
                    let num = |k: &str| b.child(k).and_then(|c| c.value(0)).and_then(Value::as_f64);
                    out.buildings.insert(
                        id,
                        BuildingRecord {
                            in_build: num("in_build").is_some_and(|v| v != 0.0),
                            last_percent: num("lastupdatedhealthpercent").map(|v| v as f32),
                            // Ctor 0x546c90: -1.
                            price: num("onepiecebuildhealthpercentprice").map_or(-1.0, |v| v as f32),
                        },
                    );
                }
                if let Some(b) = n.child("buildingpiece") {
                    let num = |k: &str| b.child(k).and_then(|c| c.value(0)).and_then(Value::as_i64);
                    out.pieces.push(Piece {
                        id,
                        owner: num("ownerbuilding"),
                        place: b.child("placename").and_then(|c| c.value(0)).and_then(Value::as_str).unwrap_or("").to_owned(),
                        keys: pieces::PieceKeys::parse(b),
                    });
                }
            } else if n.name.eq_ignore_ascii_case("link") {
                let child = n.value(0).and_then(Value::as_i64);
                for p in n.children() {
                    let parent = match p.name.strip_prefix("0x") {
                        Some(h) => i64::from_str_radix(h, 16).ok(),
                        None => p.name.parse().ok(),
                    };
                    let bone = p.value(0).and_then(Value::as_str).unwrap_or("").to_owned();
                    if let (Some(child), Some(parent)) = (child, parent) {
                        out.links.push(Link { child, parent, bone });
                    }
                }
            }
        }
        out
    }
}

fn parse_entity(n: &Node) -> Entity {
    let mut e = Entity {
        def: n.value(0).and_then(Value::as_str).unwrap_or("").to_owned(),
        id: n.value(1).and_then(Value::as_i64),
        xy: None,
        z: None,
        angles: [0.0; 3],
        scale: 1.0,
        scale_given: false,
        constrain: None,
        player: None,
        upgrade: None,
        max_upgrade: None,
        health_current: None,
        health_max: None,
        build_ground: None,
    };
    let mut ground = false;
    for c in n.children() {
        match c.name.to_ascii_lowercase().as_str() {
            "position" => {
                let f = floats(c);
                if f.len() >= 2 {
                    e.xy = Some([f[0], f[1]]);
                }
                e.z = f.get(2).copied();
            }
            "xform" => {
                let vals: Vec<&Value> = c.values().collect();
                let mut i = 0;
                while i + 1 < vals.len() {
                    let v = vals[i + 1].as_f64().unwrap_or(0.0) as f32;
                    match vals[i].as_str().map(str::to_ascii_lowercase).as_deref() {
                        Some("zl") => e.angles[0] = v,
                        Some("y") => e.angles[1] = v,
                        Some("zw") => e.angles[2] = v,
                        Some("scale") => {
                            e.scale = v;
                            e.scale_given = true;
                        }
                        _ => {}
                    }
                    i += 2;
                }
            }
            "scale" => {
                e.scale = c.value(0).and_then(Value::as_f64).unwrap_or(1.0) as f32;
                e.scale_given = true;
            }
            "constrain" => e.constrain = c.value(0).and_then(Value::as_str).map(str::to_owned),
            "player" => e.player = c.value(0).and_then(Value::as_i64),
            "upgrades" => {
                e.upgrade = c.child("currentupgrade").and_then(|u| u.value(0)).and_then(Value::as_i64);
                e.max_upgrade = c.child("max_upgrade").and_then(|u| u.value(0)).and_then(Value::as_i64);
            }
            "buildground" => ground = true,
            "zones" => {
                for a in c.children().filter(|a| a.name.eq_ignore_ascii_case("area") && a.value(0).and_then(Value::as_str).is_some_and(|s| s.eq_ignore_ascii_case("build_area"))) {
                    let Some(b) = a.child("obb2") else { continue };
                    let get = |k: &str| b.child(k).map(floats).filter(|v| v.len() >= 2);
                    if let (Some(c), Some(x)) = (get("center"), get("extent")) {
                        let ax = get("axis").unwrap_or(vec![1.0, 0.0]);
                        e.build_ground = Some([c[0], c[1], x[0], x[1], ax[0], ax[1]]);
                    }
                }
            }
            "health" => {
                if let Some(v) = c.child("value_new") {
                    let f = |k: &str| v.child(k).and_then(|n| n.value(0)).and_then(Value::as_f64).map(|x| x as f32);
                    e.health_current = f("current");
                    e.health_max = f("max");
                }
            }
            _ => {}
        }
    }
    if !ground {
        e.build_ground = None;
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inverse_round_trip() {
        let m = Matrix34::from_quat([0.1, 0.7, -0.2, 0.67], [1.0, -2.0, 3.0]);
        let i = m.then(&m.inverse());
        for (r, row) in i.rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate() {
                assert!((v - if r == c { 1.0 } else { 0.0 }).abs() < 1e-3, "{i:?}");
            }
        }
        assert!(i.pos.iter().all(|v| v.abs() < 1e-3));
    }
}
