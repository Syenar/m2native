//! Environment presets (`set/environment/NAME.set`, root `{environment}`),
//! as xScene::xEnvironment::ePresets (scene.dll 0x100b91f0) loads them and
//! each section's Apply hands them to the renderer. A mission names its
//! preset with `{"environment" "NAME"}` in its `.mi`.
//!
//! Colours are 0xAARRGGBB. The light `direction` is the direction the light
//! travels (z < 0 in every preset); shaders light with `-direction`.

use crate::material::{parse_color, rgba};
use m2_sdl::{Node, Value};
use m2_vfs::Vfs;

/// `{haze {enable}{color}{start}{end}}` (creator scene.dll 0x100b8980,
/// Apply 0x100b8830).
#[derive(Clone, Debug, PartialEq)]
pub struct Haze {
    pub enable: bool,
    pub color: u32,
    pub start: f32,
    pub end: f32,
}

/// `{light ...}` (scene.dll 0x100b8d00, Apply 0x100b8d90).
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    /// Normalised as Apply does.
    pub direction: [f32; 3],
    pub ambient: u32,
    pub diffuse: u32,
    pub specular: u32,
    pub night: bool,
    pub global_intensity: f32,
    pub local_intensity: f32,
}

/// `{sky {enable}{globalEnvironment "cube"}{luminosity}{space}}`
/// (scene.dll 0x100ba460).
#[derive(Clone, Debug, PartialEq)]
pub struct Sky {
    pub enable: bool,
    /// Cube map path; also the global environment map (xRender::global_env_map)
    /// that envmap and water materials without their own cube reflect.
    pub global_environment: String,
    pub luminosity: f32,
    pub space: bool,
}

/// `{wind {speed x y z}{amplitude a}}` (Apply scene.dll 0x100bdc50).
#[derive(Clone, Debug, PartialEq)]
pub struct Wind {
    /// xScene WindSpeed, used by particles (force.wind).
    pub speed: [f32; 3],
    /// xRender::windAmplitude, the vertex sway of grass and trees.
    pub amplitude: f32,
}

/// `{weather {enable}{density}{fx "rain"}}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub enable: bool,
    pub density: f32,
    pub fx: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Environment {
    pub name: String,
    pub haze: Haze,
    pub light: Light,
    pub sky: Sky,
    pub wind: Wind,
    pub weather: Weather,
}

impl Default for Environment {
    /// The section constructors' defaults: haze off, the default sun, no sky.
    fn default() -> Self {
        Environment {
            name: String::new(),
            haze: Haze { enable: false, color: 0xffb4_bed2, start: 3000.0, end: 4200.0 },
            light: Light {
                direction: normalize_dir([-0.78, 0.0, -0.62]),
                ambient: 0xff4b_4b4b,
                diffuse: 0xff7f_7f7f,
                specular: 0xffff_ffff,
                night: false,
                global_intensity: 1.0,
                local_intensity: 1.0,
            },
            sky: Sky { enable: false, global_environment: String::new(), luminosity: 0.0, space: false },
            wind: Wind { speed: [0.0; 3], amplitude: 0.0 },
            weather: Weather { enable: false, density: 0.0, fx: String::new() },
        }
    }
}

/// Light::Apply's normalisation: a zero vector becomes +Z, and a direction
/// with |z| < 1e-5 becomes straight down (geometry.dll Vec3::K / Vec3::_K).
fn normalize_dir(d: [f32; 3]) -> [f32; 3] {
    let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if l2 <= 1e-10 {
        return [0.0, 0.0, 1.0];
    }
    let l = l2.sqrt();
    let n = [d[0] / l, d[1] / l, d[2] / l];
    if n[2].abs() < 1e-5 {
        return [0.0, 0.0, -1.0];
    }
    n
}

fn floats(n: &Node) -> Vec<f32> {
    n.values().filter_map(Value::as_f64).map(|v| v as f32).collect()
}

fn flag(n: &Node) -> bool {
    n.value(0).and_then(Value::as_f64).map_or(true, |v| v != 0.0)
}

impl Environment {
    /// Parse a preset file's `{environment ...}` root (or its sections at
    /// top level).
    pub fn parse(name: &str, data: &[u8]) -> anyhow::Result<Environment> {
        let doc = m2_sdl::parse(data).map_err(|e| anyhow::anyhow!("{name}: {e}"))?;
        let mut env = Environment { name: name.to_owned(), ..Default::default() };
        let roots: Vec<&Node> = doc.nodes().collect();
        let sections: Vec<&Node> = match roots.iter().find(|n| n.name.eq_ignore_ascii_case("environment")) {
            Some(root) => root.children().collect(),
            None => roots,
        };
        for s in sections {
            let get = |k: &str| s.child(k);
            match s.name.to_ascii_lowercase().as_str() {
                "haze" => {
                    let h = &mut env.haze;
                    h.enable = get("enable").is_some_and(flag);
                    if let Some(c) = get("color").and_then(parse_color) {
                        h.color = c;
                    }
                    // OnMinStart / OnMinEnd (render.dll 0x1004b9d0, 0x1004b9f0) keep end > start.
                    if let Some(v) = get("start").and_then(|c| floats(c).first().copied()) {
                        h.start = v;
                        if h.end <= h.start {
                            h.end = h.start + 1.0;
                        }
                    }
                    if let Some(v) = get("end").and_then(|c| floats(c).first().copied()) {
                        h.end = v;
                        if h.end <= h.start {
                            h.start = h.end - 1.0;
                        }
                    }
                }
                "light" => {
                    let l = &mut env.light;
                    if let Some(d) = get("direction").map(floats).filter(|f| f.len() >= 3) {
                        l.direction = normalize_dir([d[0], d[1], d[2]]);
                    }
                    for (k, slot) in [("ambient", &mut l.ambient), ("diffuse", &mut l.diffuse), ("specular", &mut l.specular)] {
                        if let Some(c) = get(k).and_then(parse_color) {
                            *slot = c;
                        }
                    }
                    l.night = get("night").is_some_and(flag);
                    if let Some(v) = get("global_intensity").and_then(|c| floats(c).first().copied()) {
                        l.global_intensity = v;
                    }
                    if let Some(v) = get("local_intensity").and_then(|c| floats(c).first().copied()) {
                        l.local_intensity = v;
                    }
                }
                "sky" => {
                    let k = &mut env.sky;
                    k.enable = get("enable").is_some_and(flag);
                    if let Some(g) = get("globalenvironment").and_then(|c| c.value(0)).and_then(Value::as_str) {
                        k.global_environment = g.to_owned();
                    }
                    if let Some(v) = get("luminosity").and_then(|c| floats(c).first().copied()) {
                        k.luminosity = v;
                    }
                    k.space = get("space").is_some_and(flag);
                }
                "wind" => {
                    if let Some(s) = get("speed").map(floats).filter(|f| f.len() >= 3) {
                        env.wind.speed = [s[0], s[1], s[2]];
                    }
                    if let Some(v) = get("amplitude").and_then(|c| floats(c).first().copied()) {
                        env.wind.amplitude = v;
                    }
                }
                "weather" => {
                    env.weather.enable = get("enable").is_some_and(flag);
                    if let Some(v) = get("density").and_then(|c| floats(c).first().copied()) {
                        env.weather.density = v;
                    }
                    if let Some(f) = get("fx").and_then(|c| c.value(0)).and_then(Value::as_str) {
                        env.weather.fx = f.to_owned();
                    }
                }
                _ => {}
            }
        }
        Ok(env)
    }

    /// Load preset `name` from `set/environment/`.
    pub fn load(vfs: &Vfs, name: &str) -> anyhow::Result<Environment> {
        let path = format!("set/environment/{}.set", name.to_ascii_lowercase());
        Environment::parse(name, &vfs.read(&path)?)
    }

    /// The sun's shader constants: diffuse_intensity (rgb, intensity) and
    /// the ambient term c1 = ambient * intensity (SetupShaderLights
    /// render.dll 0x10059e70). Specular is not scaled.
    pub fn sun(&self) -> SunConstants {
        let l = &self.light;
        let d = rgba(l.diffuse);
        let a = rgba(l.ambient);
        let k = l.global_intensity;
        SunConstants {
            direction: l.direction,
            diffuse_intensity: [d[0], d[1], d[2], k],
            ambient: [a[0] * k, a[1] * k, a[2] * k, a[3] * k],
            specular: rgba(l.specular),
        }
    }

    /// Haze distances for a camera at orbit distance `distance`: both move
    /// out by max(distance - 100, 0) (eHaze::Update render.dll 0x1004bb30).
    /// None when haze is off (eHaze::On 0x1004ba30: enable, end > start,
    /// start >= 0).
    pub fn haze_range(&self, distance: f32) -> Option<(f32, f32)> {
        let h = &self.haze;
        let base = (distance - 100.0).max(0.0);
        let (s, e) = (h.start + base, h.end + base);
        (h.enable && e > s && s >= 0.0).then_some((s, e))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunConstants {
    pub direction: [f32; 3],
    pub diffuse_intensity: [f32; 4],
    pub ambient: [f32; 4],
    pub specular: [f32; 4],
}

/// Tally every preset in the install: name and whether it parses.
pub fn check_install(vfs: &Vfs) -> Vec<(String, anyhow::Result<Environment>)> {
    vfs.names()
        .into_iter()
        .filter(|n| n.starts_with("set/environment/") && n.ends_with(".set"))
        .map(|n| {
            let stem = n.rsplit('/').next().unwrap_or("").trim_end_matches(".set").to_owned();
            let r = vfs.read(&n).map_err(anyhow::Error::from).and_then(|d| Environment::parse(&stem, &d));
            (stem, r)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_preset() {
        let src = b"{environment\n{haze {enable}{color 0xff67838c}{start 75}{end 200}}\n\
            {light {direction 0.273 -0.266 -0.924}{ambient 0xff7896b4}{diffuse 0xffa0786e}{specular 0xfffff6c0}{global_intensity 1.2}}\n\
            {sky {enable}{globalEnvironment \"/texture/sky/blueclouded08\"}}\n{wind {speed 10 5 0}{amplitude 5}}}";
        let e = Environment::parse("grassland_day_new", src).unwrap();
        assert!(e.haze.enable);
        assert_eq!((e.haze.start, e.haze.end, e.haze.color), (75.0, 200.0, 0xff67838c));
        assert!((e.light.direction[2] + 0.924 / 1.0f32.hypot(0.0)).abs() < 0.01);
        let s = e.sun();
        assert!((s.ambient[0] - 0.4706 * 1.2).abs() < 1e-3);
        assert_eq!(s.diffuse_intensity[3], 1.2);
        assert_eq!(e.sky.global_environment, "/texture/sky/blueclouded08");
        assert_eq!(e.wind.amplitude, 5.0);
        assert_eq!(e.haze_range(43.6), Some((75.0, 200.0)));
        assert_eq!(e.haze_range(150.0), Some((125.0, 250.0)));
    }
}
