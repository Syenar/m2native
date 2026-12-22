//! scene.dll views inside `{fx}`.
//!
//! * fx root loader FUN_1006ae50: `sound`, `fire`, `fromfxeditor`, `endless`,
//!   `delay R` (cumulative seconds, for the views after it), `storeable`,
//!   `ground`, and views by class name.
//! * `eSpriteView::LoadLocal` (0x10034270), `GetMatrix` (0x10034670); the
//!   sprite is loaded with flags 0x608 (pixels x0.05, no half-texel inset).
//! * `eDecalView::LoadLocal` (0x1002bad0) forces orientation normal; its
//!   constructor (0x1002c170) turns on use_decal, use_direction, use_scale.
//! * Light views: loader FUN_10031f60, constructor FUN_10031ed0 (intensity 1,
//!   radius 1, radius0 0), update FUN_100326a0.

use crate::flow::FlowDef;
use crate::rng::Rp;
use crate::sdl::El;
use crate::sprite::{Animator, SpriteDef};
use crate::{Blend, Layer, Loader};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpriteOrientation {
    /// The bone matrix (yaw-only with use_direction).
    Normal,
    Billboard,
    Trace,
    /// The bone matrix as is.
    NormalXy,
    /// Bone rows 1 and 2 swapped.
    NormalXz,
    /// Bone rows 0 and 2 swapped.
    NormalYz,
}

/// A `{sprite ...}` or `{decal ...}` view.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteView {
    pub sprite: Option<SpriteDef>,
    pub orientation: SpriteOrientation,
    /// World-space offset.
    pub offset: [f32; 3],
    pub layer: Option<Layer>,
    /// F_GROUND: z from the land (and water) height.
    pub ground: bool,
    pub use_direction: bool,
    pub use_scale: bool,
    /// View flag `notify_owner`: the view's animator timer counts toward
    /// the fx minimum lifetime (FUN_1006a900).
    pub notify_owner: bool,
    /// View flag `auto_visible`: drawn only while its sprite animates
    /// (eSpriteView::Paint 0x10034540).
    pub auto_visible: bool,
    /// View flag `night_only`: the sprite animates only at night
    /// (eSpriteView::Animation 0x100344a0). Not used by fx data.
    pub night_only: bool,
}

impl SpriteView {
    pub(crate) fn load(e: El, ld: &mut Loader, decal: bool) -> SpriteView {
        let mut v = SpriteView {
            sprite: None,
            orientation: SpriteOrientation::Billboard,
            offset: [0.0; 3],
            layer: None,
            ground: false,
            use_direction: decal,
            use_scale: decal,
            notify_owner: false,
            auto_visible: false,
            night_only: false,
        };
        let mut orientation = None;
        for c in e.children() {
            match c.key().as_str() {
                "offset" => v.offset = c.v3(),
                "sprite" => {
                    if v.sprite.is_some() {
                        ld.warn(c.line(), "Sprite was already defined".into());
                    }
                    v.sprite = Some(SpriteDef::load(c, ld));
                }
                "orientation" => {
                    orientation = Some(match c.str(0).map(|s| s.to_ascii_lowercase()).as_deref() {
                        Some("normal") => SpriteOrientation::Normal,
                        Some("normalxy") => SpriteOrientation::NormalXy,
                        Some("normalxz") => SpriteOrientation::NormalXz,
                        Some("normalyz") => SpriteOrientation::NormalYz,
                        Some("trace") => SpriteOrientation::Trace,
                        Some("billboard") => SpriteOrientation::Billboard,
                        other => {
                            ld.warn(c.line(), format!("unknown sprite view orientation {other:?}"));
                            SpriteOrientation::Billboard
                        }
                    })
                }
                "layer" => v.layer = c.str(0).and_then(|n| ld.layer(n, c.line())),
                "ground" => v.ground = c.flag(),
                "use_direction" => v.use_direction = c.flag(),
                "use_scale" => v.use_scale = c.flag(),
                "notify_owner" => v.notify_owner = c.flag(),
                "auto_visible" => v.auto_visible = c.flag(),
                "night_only" => v.night_only = c.flag(),
                "use_decal" | "decal_target" | "decal_target_dynamic" | "name" | "external_params" => {}
                _ => ld.unknown(if decal { "decal" } else { "sprite view" }, &c),
            }
        }
        v.orientation = if decal {
            SpriteOrientation::Normal
        } else {
            orientation.unwrap_or(if v.ground { SpriteOrientation::Normal } else { SpriteOrientation::Billboard })
        };
        if v.sprite.is_none() {
            ld.warn(e.line(), "sprite view without a sprite".into());
        }
        v
    }

    pub fn blend(&self) -> Blend {
        self.sprite.as_ref().map(|s| s.blend()).unwrap_or(Blend::None)
    }

    /// Layer default: groundstatic on the ground, else alpha above TEST.
    pub fn layer(&self) -> Layer {
        self.layer.unwrap_or(if self.ground {
            Layer::GroundStatic
        } else if self.blend() > Blend::Test {
            Layer::Alpha
        } else {
            Layer::Entity
        })
    }
}

/// A `{light ...}` view.
#[derive(Debug, Clone, PartialEq)]
pub struct LightDef {
    pub spot: bool,
    pub animator: Option<Animator>,
    pub offset: [f32; 3],
    pub intensity: f32,
    pub radius: f32,
    pub radius0: f32,
    /// Spot cone angles, radians.
    pub angle: f32,
    pub angle0: f32,
    /// Seconds between animator restarts; 0 is none.
    pub pulse_period: Rp,
    pub effect_on_ground: bool,
    pub priority: i32,
    pub falloff: f32,
}

impl LightDef {
    pub(crate) fn load(e: El, ld: &mut Loader) -> LightDef {
        let mut l = LightDef {
            spot: false,
            animator: None,
            offset: [0.0; 3],
            intensity: 1.0,
            radius: 1.0,
            radius0: 0.0,
            angle: 0.0,
            angle0: 0.0,
            pulse_period: Rp::default(),
            effect_on_ground: false,
            priority: 0,
            falloff: 0.0,
        };
        let deg = std::f32::consts::PI / 180.0;
        for c in e.children() {
            let f = c.f32(0).unwrap_or(0.0);
            match c.key().as_str() {
                "type" => l.spot = c.str(0).is_some_and(|s| s.eq_ignore_ascii_case("spot")),
                "animator" => {
                    let a = l.animator.get_or_insert_with(Animator::default);
                    for k in c.children() {
                        if !a.load_key(&k) {
                            ld.unknown("light animator", &k);
                        }
                    }
                }
                "offset" => l.offset = c.v3(),
                "intensity" => l.intensity = f,
                "radius" | "range" => l.radius = f,
                "radius0" => l.radius0 = f,
                "angle" | "phi" => l.angle = f * deg,
                "angle0" | "theta" => l.angle0 = f * deg,
                "pulseperiod" => l.pulse_period = c.rp().unwrap_or_default(),
                "effectonground" => l.effect_on_ground = c.flag(),
                "priority" => l.priority = f as i32,
                "falloff" => l.falloff = f,
                "attenuation0" | "attenuation1" | "attenuation2" | "attenuation3" | "name" | "layer" => {}
                _ => ld.unknown("light", &c),
            }
        }
        l
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum View {
    Flow(FlowDef),
    Sprite(SpriteView),
    Decal(SpriteView),
    Light(LightDef),
    /// A view class this crate does not run (particle_system, sound views...).
    Other(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ViewDef {
    /// Delay group: views after the k-th `delay` start once the sum of the
    /// first k delays has elapsed.
    pub group: usize,
    pub view: View,
}

/// A loaded `{fx ...}` definition.
#[derive(Debug, Clone, PartialEq)]
pub struct FxDef {
    pub path: String,
    pub endless: bool,
    pub fire: bool,
    pub storeable: bool,
    pub ground: bool,
    pub from_fx_editor: bool,
    pub sound: Option<String>,
    /// `delay` values, seconds, in order.
    pub delays: Vec<Rp>,
    pub views: Vec<ViewDef>,
    /// Load problems, with line numbers.
    pub warnings: Vec<String>,
    /// Keys the loader did not know, as `context:key`, with the line.
    pub unknown: Vec<(String, u32)>,
}

impl FxDef {
    pub(crate) fn load(path: &str, root: El, ld: &mut Loader) -> FxDef {
        let mut d = FxDef {
            path: path.to_string(),
            endless: false,
            fire: false,
            storeable: false,
            ground: false,
            from_fx_editor: false,
            sound: None,
            delays: Vec::new(),
            views: Vec::new(),
            warnings: Vec::new(),
            unknown: Vec::new(),
        };
        for c in root.children() {
            let group = d.delays.len();
            let view = match c.key().as_str() {
                "sound" => {
                    d.sound = c.str(0).map(str::to_string);
                    continue;
                }
                "fire" => {
                    d.fire = c.flag();
                    continue;
                }
                "fromfxeditor" => {
                    d.from_fx_editor = c.flag();
                    continue;
                }
                "endless" => {
                    d.endless = c.flag();
                    continue;
                }
                "storeable" => {
                    d.storeable = c.flag();
                    continue;
                }
                "ground" => {
                    d.ground = c.flag();
                    continue;
                }
                "delay" => {
                    d.delays.push(c.rp().unwrap_or_default());
                    continue;
                }
                "particle_flow" => View::Flow(FlowDef::load(c, ld)),
                "sprite" => View::Sprite(SpriteView::load(c, ld, false)),
                "decal" => View::Decal(SpriteView::load(c, ld, true)),
                "light" => View::Light(LightDef::load(c, ld)),
                // ps.dll, not run here.
                "particle_system" => View::Other("particle_system".into()),
                other => {
                    ld.unknown("fx", &c);
                    View::Other(other.to_string())
                }
            };
            d.views.push(ViewDef { group, view });
        }
        d.warnings = std::mem::take(&mut ld.warnings);
        d.unknown = std::mem::take(&mut ld.unknown);
        d
    }

    pub fn flows(&self) -> impl Iterator<Item = &FlowDef> {
        self.views.iter().filter_map(|v| match &v.view {
            View::Flow(f) => Some(f),
            _ => None,
        })
    }
}
