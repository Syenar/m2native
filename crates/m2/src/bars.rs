//! Health and mana bars over units and buildings: the game's SceneBars
//! (healthbar.cpp, docs/hud.md "Health bars").
//!
//! Each entity with health gets a `TMP_INGAME_HEALTHBAR` (and a
//! `TMP_INGAME_MANABAR` when it has mana) (0x5abe70). Per frame
//! (0x5ab3e0) a bar shows when its entity is selected, or when the bar
//! mode says so: `all` shows every bar, `cursor` only the one under the
//! cursor (0x5ac210); holding Alt shows all (0x628570). Bars are hidden
//! for entities inside a building (0x5aad90), out of view, under the fog
//! (0x5ac7f0) or at zero health. The bar's anchor is the entity's position
//! moved by its radius along the ground towards the bottom of the screen
//! (the two `ScreenToWorld` calls at the screen's top and bottom centre),
//! projected; the bar is centred on it horizontally, its top at the anchor
//! plus `m2HpBarVOffset`. Only the width scales (0x5aac30): a building's
//! by max(1, radius / `m2HpBarBuildScaleStd`), and with
//! `m2HpBarScaleEnable` by `Max + (Min - Max) * t`, t the camera distance's
//! share of `cam_distanceMin`..`cam_distanceMax` (clamped). The mana bar's
//! top is two bar heights lower. `bar_color` follows the diplomacy
//! (0x5aa920): `M2_BAR_HEALTH_PLAYER`/`ALLY`/`ENEMY`/`NEUTRAL`.
//!
//! The cvars come from `/interface/cs/unitbars.con` (run by
//! `m2startup.con`): mode `cursor`, scale 0.33 .. 1.3, building standard
//! 1.3, offset 0. The player's `healthbar_mode` option replaces the mode.

use m2_ui::{Component, Gui, Value, Window};
use m2_vfs::Vfs;

use crate::world::{Id, World};

/// The SceneBars cvars.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarCvars {
    pub all: bool,
    pub scale_enable: bool,
    pub scale_min: f32,
    pub scale_max: f32,
    pub build_std: f32,
    pub v_offset: f32,
}

impl Default for BarCvars {
    /// The static defaults (initialisers at 0x86b1f0 .. 0x86b300): mode
    /// `all`, scaling on, 0.5 .. 4.0, building standard 4.0.
    fn default() -> Self {
        BarCvars { all: true, scale_enable: true, scale_min: 0.5, scale_max: 4.0, build_std: 4.0, v_offset: 0.0 }
    }
}

impl BarCvars {
    /// Apply a console script's `name value` lines (`;` starts a comment).
    pub fn apply(&mut self, text: &str) {
        for line in text.lines() {
            let line = line.split(';').next().unwrap_or("").trim();
            let mut it = line.split_whitespace();
            let (Some(k), Some(v)) = (it.next(), it.next()) else { continue };
            let v = v.trim_matches('"');
            let f = v.parse::<f32>().ok();
            match k.to_ascii_lowercase().as_str() {
                "m2hpbarsmode" => self.all = v.eq_ignore_ascii_case("all"),
                "m2hpbarscaleenable" => self.scale_enable = f.is_some_and(|f| f != 0.0),
                "m2hpbarscalemin" => self.scale_min = f.unwrap_or(self.scale_min),
                "m2hpbarscalemax" => self.scale_max = f.unwrap_or(self.scale_max),
                "m2hpbarbuildscalestd" => self.build_std = f.unwrap_or(self.build_std),
                "m2hpbarvoffset" => self.v_offset = f.unwrap_or(self.v_offset),
                _ => {}
            }
        }
    }

    pub fn load(vfs: &Vfs) -> BarCvars {
        let mut c = BarCvars::default();
        if let Ok(b) = vfs.read("interface/cs/unitbars.con") {
            c.apply(&String::from_utf8_lossy(&b));
        }
        c
    }

    /// 0x5aac30: the width scale of a bar.
    pub fn scale(&self, building_radius: Option<f32>, distance: f32, dist_min: f32, dist_max: f32) -> f32 {
        let base = building_radius.map_or(1.0, |r| (r / self.build_std).max(1.0));
        if !self.scale_enable {
            return base;
        }
        let span = dist_max - dist_min;
        if span.abs() < 1e-5 || span < 0.0 {
            return self.scale_max * base;
        }
        let t = (distance - dist_min) / span;
        if t > 1.0 {
            return self.scale_min * base;
        }
        if t < 0.0 {
            return self.scale_max * base;
        }
        (self.scale_min + (self.scale_max - self.scale_min) * (1.0 - t)) * base
    }
}

/// `bar_color` by relation (0x5aa920).
pub fn bar_color(relation: u8) -> &'static str {
    match relation {
        3 => "M2_BAR_HEALTH_PLAYER",
        2 => "M2_BAR_HEALTH_ALLY",
        1 => "M2_BAR_HEALTH_ENEMY",
        _ => "M2_BAR_HEALTH_NEUTRAL",
    }
}

/// One bar to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub id: Id,
    /// Anchor on screen (centre, top).
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    /// Health and mana in percent; mana when the entity has some.
    pub health: i32,
    pub mana: Option<i32>,
    pub color: &'static str,
}

pub struct Bars {
    pub cvars: BarCvars,
    health: Option<Component>,
    mana: Option<Component>,
}

impl Bars {
    pub fn new(gui: &Gui, vfs: &Vfs) -> Bars {
        Bars { cvars: BarCvars::load(vfs), health: gui.template(vfs, "TMP_INGAME_HEALTHBAR"), mana: gui.template(vfs, "TMP_INGAME_MANABAR") }
    }

    /// Whether `id`'s bar shows this frame (before the view tests).
    pub fn shown(&self, w: &World, id: Id, sel: Option<Id>, hover: Option<Id>, all: bool) -> bool {
        let Some(e) = w.ents.get(&id) else { return false };
        if !e.alive || !e.visible() || e.inside.is_some() || e.max_hp <= 0.0 || e.hp <= 0.0 || !w.seen(e) {
            return false;
        }
        sel == Some(id) || all || hover == Some(id)
    }

    /// The window of this frame's bars.
    pub fn window(&self, bars: &[Bar], size: (i32, i32)) -> Option<Window> {
        let health = self.health.as_ref()?;
        let mut root = Component::new("Panel");
        root.name = "SCENE_BARS".into();
        root.props.set("width", Value::Int(size.0));
        root.props.set("height", Value::Int(size.1));
        root.props.set("transparent", Value::Bool(true));
        root.props.set("mouse_transparent", Value::Bool(true));
        let hw = health.props.int("width").max(1);
        let hh = health.props.int("height").max(1);
        for b in bars {
            let width = (hw as f32 * b.scale).round() as i32;
            let left = (b.x - width as f32 / 2.0).round() as i32;
            let top = (b.y + self.cvars.v_offset).round() as i32;
            let mut c = health.clone();
            c.name = format!("hp{}", b.id);
            c.props.set("left", Value::Int(left));
            c.props.set("top", Value::Int(top));
            c.props.set("width", Value::Int(width));
            c.props.set("align", Value::Str("AL_NONE".into()));
            if let Some(p) = c.find_mut("obj_health_prog") {
                p.props.set("value", Value::Int(b.health));
                p.props.set("bar_color", Value::Str(b.color.into()));
            }
            root.children.push(c);
            if let (Some(m), Some(v)) = (&self.mana, b.mana) {
                let mut c = m.clone();
                c.name = format!("mp{}", b.id);
                c.props.set("left", Value::Int(left));
                c.props.set("top", Value::Int(top + 2 * hh));
                c.props.set("width", Value::Int(width));
                c.props.set("align", Value::Str("AL_NONE".into()));
                if let Some(p) = c.find_mut("obj_mana_prog") {
                    p.props.set("value", Value::Int(v));
                }
                root.children.push(c);
            }
        }
        let mut win = Window { name: "SCENE_BARS".into(), path: String::new(), root, report: Default::default(), input: Default::default() };
        win.layout(size.0, size.1);
        Some(win)
    }
}

/// Percent of a bar: 0x5ab3e0 sets `value` to hp / max × 100.
pub fn percent(v: f32, max: f32) -> i32 {
    if max <= 0.0 {
        return 0;
    }
    ((v / max).clamp(0.0, 1.0) * 100.0) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_script_sets_the_cvars() {
        let mut c = BarCvars::default();
        c.apply("; comment\nm2HpBarsMode \"cursor\"\n\nm2HpBarScaleEnable 1\nm2HpBarScaleMin 0.33\nm2HpBarScaleMax 1.3\nm2HpBarBuildScaleStd 1.3\nm2HpBarVOffset 0.0");
        assert!(!c.all);
        assert_eq!((c.scale_min, c.scale_max, c.build_std), (0.33, 1.3, 1.3));
        // Nearest: the maximum; farthest: the minimum; halfway between.
        assert!((c.scale(None, 18.0, 18.0, 50.0) - 1.3).abs() < 1e-5);
        assert!((c.scale(None, 60.0, 18.0, 50.0) - 0.33).abs() < 1e-5);
        assert!((c.scale(None, 34.0, 18.0, 50.0) - (0.33 + 0.97 * 0.5)).abs() < 1e-5);
        // A building of radius 2.6 is twice as wide; a small one not narrower.
        assert!((c.scale(Some(2.6), 18.0, 18.0, 50.0) - 2.6).abs() < 1e-5);
        assert!((c.scale(Some(0.5), 18.0, 18.0, 50.0) - 1.3).abs() < 1e-5);
        c.scale_enable = false;
        assert_eq!(c.scale(None, 34.0, 18.0, 50.0), 1.0);
        assert_eq!(bar_color(3), "M2_BAR_HEALTH_PLAYER");
        assert_eq!(bar_color(1), "M2_BAR_HEALTH_ENEMY");
        assert_eq!(percent(30.0, 120.0), 25);
    }

    #[test]
    fn install_bars_use_the_templates() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let bars = Bars::new(&gui, &vfs);
        assert!(!bars.cvars.all, "unitbars.con sets the cursor mode");
        let win = bars.window(&[Bar { id: 7, x: 200.0, y: 100.0, scale: 1.3, health: 50, mana: Some(25), color: "M2_BAR_HEALTH_ENEMY" }], (1024, 768)).unwrap();
        let hp = win.root.find("hp7").unwrap();
        assert_eq!((hp.frame.x, hp.frame.y, hp.frame.w, hp.frame.h), (148, 100, 104, 7));
        let prog = win.root.find("hp7").unwrap().find("obj_health_prog").unwrap();
        assert_eq!(prog.client.w, 104);
        assert_eq!(m2_ui::gui::progress_rect(prog).w, 52);
        let mp = win.root.find("mp7").unwrap();
        assert_eq!(mp.frame.y, 114);
    }
}
