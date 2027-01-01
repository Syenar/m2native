//! The options window (`OPTIONS`, Game::Ui::OptionsWindow, ctor 0x60da80;
//! actions 0x60e480; pages 0x60fca0: video 0, sound 1, game 2, hot keys 3,
//! more video 4). Every change applies at once; Accept (0x60dd40) keeps
//! and saves `m2_options.set`, Cancel (0x60dd70) and Escape go back to the
//! options the window opened with, Default (0x65f6e0) loads the shipped
//! defaults, and the Low/Medium/High buttons the video presets
//! (`/interface/cs/<level>_video_options.set`).
//!
//! Controls and their options (0x60e480 and the window's update 0x60f3b0):
//! `ToggleWindowed` = not `screen/full_screen`; `LIST_Resolution` =
//! `screen/resolution` ("WxH", modes at least 1024 wide, with the aspect
//! after a tab, 8:5 shown as 16:10 and 5:4 as 10:8, largest first);
//! `SLIDER_Gamma1` 0..10 = 1 + 0.1·s; `SLIDER_ShadowmapQuality` off ..
//! highest; `SLIDER_TexturesQuality`, `SLIDER_TextureFiltering`,
//! `SLIDER_FX_quality`, `SLIDER_LightsQuality`, `SLIDER_ModelQuality`;
//! `COUNTER_Anisotropy`; `COUNTER_Antialiasing` (Off + the device's
//! sample counts, 0x660550 / 0x610050); `Refraction`, `ToggleGlow` (glow 0.5 / 0),
//! `ToggleVsinc`, `GrassRender`; the sound sliders 0..10 = s·0.1 of
//! `m2_audio/master`, `music`, `sfx`, `voice`, `interface`, `environment`;
//! `COUNTER_HBarMode` (`#uiAllUnits`, `#uiUnitsMouseover`) =
//! `healthbar_mode` all / over_cursors; `ToggleVideos` = not
//! `startup_video`; `ToggleEmotions` = `show_emotions`; `ToggleHold` = not
//! `auto_pause`; `ToggleCheckUpdate` = `check_update`;
//! `ToggleShopAutorisation` (hidden) = `skip_shop_autorisation`. The
//! preset buttons stay down for the chosen preset (0x60ff20), and opening
//! sets the preset to custom. The hot-key page is
//! the game's fixed text (`#uiHKeys...`), followed here by the port's
//! bindings as the profile keeps them.

use m2_ui::{Gui, Input, ListItem, UiEvent, Value, Window};
use m2_vfs::Vfs;

use crate::options::{self, Settings};

/// What the window asks of the program.
#[derive(Debug, Clone, PartialEq)]
pub enum OptionsAct {
    None,
    /// Apply these options now (live preview).
    Apply(Box<Settings>),
    /// Accept: apply, save and close.
    Accept(Box<Settings>),
    /// Cancel: back to these, and close.
    Cancel(Box<Settings>),
}

/// The pages (0x60fca0) and their panels' aliases.
const PAGES: [(&str, &str); 5] = [("OptionsWindow_Video", "panel_video_visible"), ("OptionsWindow_Sound", "panel_sounds_visible"), ("OptionsWindow_Game", "panel_game_visible"), ("OptionsWindow_HotKeys", "panel_hotkeys_visible"), ("OptionsWindow_VideoAdd", "panel_videoex_visible")];

/// The hot-key page text (0x60dd90).
pub const HOTKEYS: &str = "#uiHKeys #uiHKeysMainCtrls #uiHKeysWASD #uiHKeysMWheel #uiHKeysMB3 #uiHKeysMB1 #uiHKeys2MB1 #uiHKeysMB2 #uiHKeysAddCtrls #uiHKeysQSave #uiHKeysQload #uiHKeysSpace #uiHKeysSpeed #uiHKeysFocus #uiHKeysTild #uiHKeysQuests #uiHKeysBuild #uiHKeysYes #uiHKeysNo #uiHKeysInfo #uiHKeysVisitors #uiHKeysGrave #uiHKeysFlags #uiHKeysAtack #uiHKeysDef #uiHKeysExpl #uiHKeysFear #uiHKeysUp100 #uiHKeysUp500 ";

/// Sliders: (component, option path, names of its steps or None for a
/// 0..10 float scale with this factor and offset).
enum SliderKind {
    Names(&'static [&'static str]),
    /// value = offset + s × step.
    Scale(f32, f32),
    /// The model slider is 1 − index (0 high, 1 low).
    Reversed(&'static [&'static str]),
}

const SLIDERS: [(&str, &str, SliderKind); 12] = [
    ("SLIDER_Gamma1", "video/gamma", SliderKind::Scale(1.0, 0.1)),
    ("SLIDER_ShadowmapQuality", "video/shadow_quality", SliderKind::Names(&options::SHADOW)),
    ("SLIDER_TexturesQuality", "video/texture_quality", SliderKind::Names(&options::TEXTURE)),
    ("SLIDER_TextureFiltering", "video/texture_filtering", SliderKind::Names(&options::FILTERING)),
    ("SLIDER_FX_quality", "video/fx_quality", SliderKind::Names(&options::FX)),
    ("SLIDER_LightsQuality", "video/lights_quality", SliderKind::Names(&options::LIGHTS)),
    ("SLIDER_ModelQuality", "video/model_quality", SliderKind::Reversed(&options::MODEL)),
    ("SLIDER_MasterSound", "audio/m2_audio/master", SliderKind::Scale(0.0, 0.1)),
    ("SLIDER_Music", "audio/m2_audio/music", SliderKind::Scale(0.0, 0.1)),
    ("SLIDER_SoundsFX", "audio/m2_audio/sfx", SliderKind::Scale(0.0, 0.1)),
    ("SLIDER_voice", "audio/m2_audio/voice", SliderKind::Scale(0.0, 0.1)),
    ("SLIDER_Interface", "audio/m2_audio/interface", SliderKind::Scale(0.0, 0.1)),
];

/// Sliders not in `SLIDERS` with the same scale as the sound ones.
const AMBIENT: (&str, &str) = ("SLIDER_Ambient", "audio/m2_audio/environment");

/// Checkboxes: (component, option path, inverted).
const CHECKS: [(&str, &str, bool); 10] = [
    ("ToggleWindowed_CHECKBOX", "video/screen/full_screen", true),
    ("ToggleVsinc_CHECKBOX", "video/screen/vertical_sync", false),
    ("Refraction_CHECKBOX", "video/refraction", false),
    ("ToggleGlow_CHECKBOX", "video/glow", false),
    ("GrassRender_CHECKBOX", "video/grass", false),
    ("ToggleVideos_CHECKBOX", "game_specific/startup_video", true),
    ("ToggleEmotions_CHECKBOX", "game_specific/show_emotions", false),
    ("ToggleHold_CHECKBOX", "game_specific/auto_pause", true),
    ("ToggleCheckUpdate_CHECKBOX", "game_specific/check_update", false),
    // Hidden by the layout (`b_visible` false), still filled (0x60f290).
    ("ToggleShopAutorisation_CHECKBOX", "game_specific/skip_shop_autorisation", false),
];

/// The preset buttons, low to high (0x9c0520 [O], order I).
const PRESET_BUTTONS: [&str; 3] = ["but_detail_low", "but_detail_medium", "but_detail_high"];

/// The antialiasing modes the counter offers after "Off": like the game,
/// each multisample count from 2x the device supports (0x660550 builds the
/// list at start-up with `MultiSampleSupported`, 0x610050 puts it in
/// `counter_values`); here the counts of the wgpu device
/// ([`m2_render::gpu::sample_counts`]), or 4x, which WebGPU guarantees,
/// before a device exists.
fn aa_modes() -> Vec<String> {
    let counts = m2_render::gpu::sample_counts();
    if counts.is_empty() { vec!["4x".to_owned()] } else { counts.iter().map(|n| format!("{n}x")).collect() }
}

/// The counter's value for `screen/antialiasing/mode` (0x60e9f0: none and
/// nonmaskable show Off; a mode the device lacks shows Off too [I]).
fn aa_value(mode: &str, modes: &[String]) -> String {
    let m = mode.trim().trim_matches('"');
    modes.iter().find(|a| a.eq_ignore_ascii_case(m)).cloned().unwrap_or_else(|| "#uiOptValueOff".to_owned())
}

/// The mode for the counter's value. The game stores the shown entry's
/// index + 2 as the D3D type (0x60f500), which names the right mode only
/// while the device's list has no gaps; the port stores the entry's own
/// name [I].
fn aa_mode(value: &str, modes: &[String]) -> String {
    modes.iter().find(|a| a.eq_ignore_ascii_case(value.trim())).cloned().unwrap_or_else(|| "none".to_owned())
}

/// The resolution rows (0x60f3b0, texts made by 0x660550): modes at least
/// 1024 wide, each once, largest first, as `WxH\t(a:b)` with b the first of
/// 1..25 that makes W·b a multiple of H, 8:5 as 16:10 and 5:4 as 10:8; a
/// mode with none (1366x768) is `WxH\tTV`.
pub fn resolution_rows(modes: &[(u32, u32)]) -> Vec<(String, String)> {
    let mut m: Vec<(u32, u32)> = modes.iter().copied().filter(|(w, _)| *w >= 1024).collect();
    m.sort();
    m.dedup();
    m.reverse();
    m.into_iter()
        .map(|(w, h)| {
            let g = gcd(w, h).max(1);
            let aspect = match (w / g, h / g) {
                (_, b) if b > 25 => "TV".to_string(),
                (8, 5) => "(16:10)".to_string(),
                (5, 4) => "(10:8)".to_string(),
                (a, b) => format!("({a}:{b})"),
            };
            (format!("{w}x{h}"), format!("{w}x{h}\t{aspect}"))
        })
        .collect()
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

pub struct OptionsWin {
    /// What the window opened with (Cancel goes back to it).
    pub start: Settings,
    pub cur: Settings,
    /// Shipped defaults and presets.
    defaults: Settings,
    page: usize,
    /// The resolution rows (tag, text).
    pub modes: Vec<(String, String)>,
    pub scroll: usize,
}

impl OptionsWin {
    pub fn new(vfs: &Vfs, cur: Settings, modes: &[(u32, u32)]) -> OptionsWin {
        // Without the monitor's modes (no window yet) the stored one is listed [I].
        let known: Vec<(u32, u32)> = if modes.is_empty() { cur.resolution().into_iter().collect() } else { modes.to_vec() };
        // Opening sets the preset to custom (0x610050 → 0x60ff20(0)) [O];
        // Cancel goes back to the stored one.
        let start = cur.clone();
        let mut cur = cur;
        cur.set("video/video_preset", options::PRESET[0]);
        OptionsWin { start, cur, defaults: Settings::defaults(vfs), page: 0, modes: resolution_rows(&known), scroll: 0 }
    }

    /// Put the options into the controls.
    pub fn fill(&self, win: &mut Window, gui: &Gui, vfs: &Vfs) {
        for (i, (_, alias)) in PAGES.iter().enumerate() {
            win.set_var(alias, Value::Bool(i == self.page));
        }
        let s = &self.cur;
        let set = |win: &mut Window, name: &str, k: &str, v: Value| {
            if let Some(c) = win.root.find_mut(name) {
                c.props.set(k, v);
            }
        };
        for (name, path, kind) in SLIDERS.iter().map(|(a, b, c)| (*a, *b, c)).chain(std::iter::once((AMBIENT.0, AMBIENT.1, &SliderKind::Scale(0.0, 0.1)))) {
            let v = match kind {
                SliderKind::Names(n) => options::enum_index(&s.word(path), n).unwrap_or(n.len() - 1) as i32,
                SliderKind::Reversed(n) => 1 - options::enum_index(&s.word(path), n).unwrap_or(0) as i32,
                SliderKind::Scale(off, step) => ((s.float(path, *off) - off) / step).round().clamp(0.0, 10.0) as i32,
            };
            set(win, name, "value", Value::Int(v));
        }
        for (name, path, inv) in CHECKS {
            let on = if path == "video/glow" { s.float(path, 0.0) > 0.0 } else { s.bool(path) };
            set(win, name, "checked", Value::Bool(on != inv));
        }
        // 0x60e550 / 0x60f3c0: the V-sync box is active only in full
        // screen (`ToggleVsinc` active = `screen/full_screen`) [O]; the real
        // game, windowed, showed it grey [R].
        set(win, "ToggleVsinc_CHECKBOX", "active", Value::Bool(s.bool("video/screen/full_screen")));
        // Anisotropy: off, 2x .. 16x; antialiasing as the game lists it.
        let an = options::enum_index(&s.word("video/anisotropy"), &options::ANISOTROPY).unwrap_or(0);
        if let Some(c) = win.root.find_mut("COUNTER_Anisotropy") {
            c.props.set("counter_values", Value::Str("#uiOptValueOff,2x,4x,8x,16x".into()));
            c.props.set("value", Value::Str(if an == 0 { "#uiOptValueOff".into() } else { options::ANISOTROPY[an].into() }));
        }
        if let Some(c) = win.root.find_mut("COUNTER_Antialiasing") {
            let modes = aa_modes();
            let vals: Vec<&str> = std::iter::once("#uiOptValueOff").chain(modes.iter().map(|m| m.as_str())).collect();
            c.props.set("counter_values", Value::Str(vals.join(",")));
            c.props.set("value", Value::Str(aa_value(&s.word("video/screen/antialiasing/mode"), &modes)));
        }
        let hb = if s.bars_mode() == options::BarsMode::All { "#uiAllUnits" } else { "#uiUnitsMouseover" };
        set(win, "COUNTER_HBarMode", "value", Value::Str(hb.into()));
        // The preset buttons (checkbox mode): only the chosen preset's is
        // down (0x60ff20, preset 1..3) [O]; a slider change keeps it, as
        // nothing but the preset buttons and opening sets `video_preset`.
        let preset = options::enum_index(&s.word("video/video_preset"), &options::PRESET).unwrap_or(0);
        for (i, b) in PRESET_BUTTONS.iter().enumerate() {
            set(win, b, "checked", Value::Bool(preset == i + 1));
        }
        // The resolution list, the current mode picked.
        let cur = s.resolution().map(|(w, h)| format!("{w}x{h}"));
        let items: Vec<ListItem> = self.modes.iter().map(|(_, t)| ListItem { captions: Vec::new(), textures: Vec::new(), vars: vec![("item_text".into(), Value::Str(t.replace('\t', "   ")))] }).collect();
        let sel = self.modes.iter().position(|(tag, _)| Some(tag) == cur.as_ref());
        win.fill_list(gui, vfs, "LIST_Resolution", &items, sel, Some(self.scroll));
        // The hot keys: the game's text, then the port's bindings.
        let mut text: Vec<String> = HOTKEYS.split_whitespace().map(|k| gui.loc.resolve(k).to_owned()).collect();
        text.push("<br>".into());
        for (name, key) in s.keys.list().into_iter().filter(|(_, k)| !k.is_empty()) {
            text.push(format!("<br>{name}: {key}"));
        }
        if let Some(c) = win.root.find_mut("Hotkeys_SCROLLTEXT") {
            c.props.set("caption", Value::Str(text.join(" ")));
            c.props.set("word_wrap", Value::Bool(true));
        }
    }

    /// Read a changed control back into the options.
    fn read(&mut self, win: &Window, name: &str) -> bool {
        let Some(c) = win.root.find(name) else { return false };
        let s = &mut self.cur;
        if let Some((_, path, kind)) = SLIDERS.iter().find(|(n, _, _)| *n == name).map(|(a, b, c)| (*a, *b, c)).or((name == AMBIENT.0).then_some((AMBIENT.0, AMBIENT.1, &SliderKind::Scale(0.0, 0.1)))) {
            let v = c.props.int("value");
            match kind {
                SliderKind::Names(n) => s.set(path, n[(v.max(0) as usize).min(n.len() - 1)]),
                SliderKind::Reversed(n) => s.set(path, n[((1 - v).max(0) as usize).min(n.len() - 1)]),
                SliderKind::Scale(off, step) => s.set(path, format!("{}", off + v as f32 * step)),
            }
            return true;
        }
        if let Some((_, path, inv)) = CHECKS.iter().find(|(n, _, _)| *n == name) {
            let on = c.props.bool("checked") != *inv;
            if *path == "video/glow" {
                s.set(path, if on { "0.5" } else { "0" });
            } else {
                s.set_bool(path, on);
            }
            return true;
        }
        match name {
            "COUNTER_HBarMode" => {
                let all = c.props.str("value").eq_ignore_ascii_case("#uiAllUnits");
                s.set("game_specific/healthbar_mode", if all { "all" } else { "over_cursors" });
                true
            }
            "COUNTER_Antialiasing" => {
                s.set("video/screen/antialiasing/mode", aa_mode(&c.props.str("value"), &aa_modes()));
                true
            }
            "COUNTER_Anisotropy" => {
                let v = c.props.str("value");
                let i = options::enum_index(&v, &options::ANISOTROPY).unwrap_or(0);
                s.set("video/anisotropy", options::ANISOTROPY[i]);
                true
            }
            _ => false,
        }
    }

    /// Load a preset file over the options.
    fn preset(&mut self, vfs: &Vfs, name: &str) {
        if let Ok(b) = vfs.read(&format!("interface/cs/{name}_video_options.set")) {
            self.cur.merge(&b);
            self.cur.set("video/video_preset", name);
        }
    }

    /// Route a mouse event. The window events are the window's own.
    pub fn input(&mut self, win: &mut Window, gui: &Gui, vfs: &Vfs, input: Input, evs: &[UiEvent]) -> OptionsAct {
        let mut changed = false;
        if let Some(name) = win.control_input(input) {
            changed |= self.read(win, &name);
        }
        if let Input::Down { x, y, .. } = input {
            if let Some(i) = win.list_item_at("LIST_Resolution", x, y) {
                if let Some((tag, _)) = self.modes.get(i) {
                    self.cur.set("video/screen/resolution", tag.clone());
                    changed = true;
                }
            }
        }
        for e in evs {
            let UiEvent::Message { action, message, component } = e else { continue };
            if !message.eq_ignore_ascii_case("MT_MOUSELCLICK") {
                continue;
            }
            let _ = component;
            let Some(a) = action.as_deref() else { continue };
            if let Some(p) = PAGES.iter().position(|(n, _)| *n == a) {
                self.page = p;
                changed = true;
                continue;
            }
            match a {
                "OptionsWindow_Accept" => return OptionsAct::Accept(Box::new(self.cur.clone())),
                "OptionsWindow_Cancel" => return OptionsAct::Cancel(Box::new(self.start.clone())),
                "OptionsWindow_SetDefaults" => {
                    let keys = self.cur.keys.clone();
                    self.cur = self.defaults.clone();
                    self.cur.keys = keys;
                    changed = true;
                }
                "OptionsWindow_LowVideoPreset" => {
                    self.preset(vfs, "low");
                    changed = true;
                }
                "OptionsWindow_MedVideoPreset" => {
                    self.preset(vfs, "medium");
                    changed = true;
                }
                "OptionsWindow_HighVideoPreset" => {
                    self.preset(vfs, "high");
                    changed = true;
                }
                _ => {}
            }
        }
        // A checkbox toggles itself (`b_checkbox_mode`): read those that
        // no longer show the option.
        for (name, path, inv) in CHECKS {
            let on = if path == "video/glow" { self.cur.float(path, 0.0) > 0.0 } else { self.cur.bool(path) };
            if win.root.find(name).is_some_and(|c| c.props.bool("checked") != (on != inv)) {
                changed |= self.read(win, name);
            }
        }
        if changed {
            self.fill(win, gui, vfs);
            return OptionsAct::Apply(Box::new(self.cur.clone()));
        }
        OptionsAct::None
    }

    /// The wheel scrolls the resolution list.
    pub fn wheel(&mut self, win: &mut Window, gui: &Gui, vfs: &Vfs, notches: i32) {
        let rows = win.list_geometry(gui, vfs, "LIST_Resolution").map_or(5, |g| g.shown());
        let max = self.modes.len().saturating_sub(rows);
        self.scroll = (self.scroll as i64 - notches as i64).clamp(0, max as i64) as usize;
        self.fill(win, gui, vfs);
    }

    /// Escape cancels, Enter accepts (0x60e480).
    pub fn key(&self, enter: bool) -> OptionsAct {
        if enter { OptionsAct::Accept(Box::new(self.cur.clone())) } else { OptionsAct::Cancel(Box::new(self.start.clone())) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use m2_ui::MouseButton;

    #[test]
    fn resolutions_as_the_game_lists_them() {
        let r = resolution_rows(&[(800, 600), (1280, 1024), (1920, 1080), (1680, 1050), (1920, 1080), (1024, 768), (1366, 768)]);
        let t: Vec<&str> = r.iter().map(|x| x.1.as_str()).collect();
        assert_eq!(t, ["1920x1080\t(16:9)", "1680x1050\t(16:10)", "1366x768\tTV", "1280x1024\t(10:8)", "1024x768\t(4:3)"]);
        assert_eq!(r[0].0, "1920x1080");
    }

    #[test]
    fn antialiasing_counter_values() {
        let m: Vec<String> = ["2x", "4x", "8x"].map(String::from).to_vec();
        assert_eq!(aa_value("none", &m), "#uiOptValueOff");
        assert_eq!(aa_value("nonmaskable", &m), "#uiOptValueOff");
        assert_eq!(aa_value("\"8x\"", &m), "8x");
        assert_eq!(aa_value("16x", &m), "#uiOptValueOff");
        assert_eq!(aa_mode("#uiOptValueOff", &m), "none");
        assert_eq!(aa_mode("2x", &m), "2x");
        // No device yet: 4x, which WebGPU guarantees.
        if m2_render::gpu::sample_counts().is_empty() {
            assert_eq!(aa_modes(), ["4x"]);
        }
    }

    /// The window's frame at 3840x2160 [R run r74-27080, OPTIONS opened by
    /// OpenOptionsWindowAction from the main menu, record_guitree.js
    /// "options"]: panel_window (1470,120,900,600), panel_buttons
    /// (1635,670,570,25), the title "Options".
    #[test]
    fn install_options_frame_matches_run_74() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut win = gui.window(&vfs, "OPTIONS").unwrap();
        win.layout(3840, 2160);
        let rect = |n: &str| {
            let c = win.root.find(n).unwrap().client;
            (c.x, c.y, c.w, c.h)
        };
        assert_eq!(rect("panel_window"), (1470, 120, 900, 600));
        assert_eq!(rect("panel_buttons"), (1635, 670, 570, 25));
        assert_eq!(gui.loc.resolve(&win.root.find("win_title_text").unwrap().props.str("caption")), "Options");
    }

    #[test]
    fn install_options_window_changes_and_cancels() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        let mut win = gui.window(&vfs, "OPTIONS").unwrap();
        win.layout(1024, 768);
        let s = Settings::defaults(&vfs);
        let mut o = OptionsWin::new(&vfs, s.clone(), &[(1920, 1080), (1280, 1024)]);
        o.fill(&mut win, &gui, &vfs);
        win.layout(1024, 768);
        // The shipped defaults: full screen, shadows high, master 0.75.
        assert!(!win.root.find("ToggleWindowed_CHECKBOX").unwrap().props.bool("checked"));
        assert_eq!(win.root.find("SLIDER_ShadowmapQuality").unwrap().props.int("value"), 3);
        assert_eq!(win.root.find("SLIDER_MasterSound").unwrap().props.int("value"), 8);
        // The sound page; the music slider's left button lowers it a step.
        let click = |o: &mut OptionsWin, win: &mut Window, x: i32, y: i32| {
            let mut last = OptionsAct::None;
            for i in [Input::Move { x, y }, Input::Down { x, y, button: MouseButton::Left }, Input::Up { x, y, button: MouseButton::Left }] {
                let evs = win.handle(i);
                let a = o.input(win, &gui, &vfs, i, &evs);
                if a != OptionsAct::None {
                    last = a;
                }
            }
            win.layout(1024, 768);
            last
        };
        let r = win.root.find("but_opt_sounds").unwrap().client;
        click(&mut o, &mut win, r.x + 5, r.y + 5);
        assert!(win.root.find("PANEL_sounds").unwrap().visible());
        let m = win.root.find("SLIDER_Music").unwrap().client;
        let a = click(&mut o, &mut win, m.x + 5, m.y + m.h / 2);
        let OptionsAct::Apply(cur) = a else { panic!("{a:?}") };
        assert!((cur.audio().music - 0.9).abs() < 1e-5);
        // The game page: the health bar mode counter cycles.
        let r = win.root.find("but_opt_game").unwrap().client;
        click(&mut o, &mut win, r.x + 5, r.y + 5);
        let c = win.root.find("COUNTER_HBarMode").unwrap().client;
        let a = click(&mut o, &mut win, c.x + c.w - 5, c.y + c.h / 2);
        let OptionsAct::Apply(cur) = a else { panic!("{a:?}") };
        assert_eq!(cur.bars_mode(), options::BarsMode::All);
        // Opening made the preset custom; a preset button is the only one down.
        assert_eq!(o.cur.word("video/video_preset"), "custom");
        let r = win.root.find("but_opt_video").unwrap().client;
        click(&mut o, &mut win, r.x + 5, r.y + 5);
        for b in ["but_detail_high", "but_detail_low"] {
            let r = win.root.find(b).unwrap().client;
            click(&mut o, &mut win, r.x + 5, r.y + 5);
        }
        assert_eq!(o.cur.word("video/video_preset"), "low");
        let down: Vec<bool> = PRESET_BUTTONS.iter().map(|b| win.root.find(b).unwrap().props.bool("checked")).collect();
        assert_eq!(down, [true, false, false]);
        assert_eq!(win.root.find("COUNTER_Antialiasing").unwrap().props.str("counter_values"), format!("#uiOptValueOff,{}", aa_modes().join(",")));
        // Cancel gives back what the window opened with.
        let r = win.root.find("but_cancel").unwrap().client;
        let a = click(&mut o, &mut win, r.x + 5, r.y + 5);
        assert_eq!(a, OptionsAct::Cancel(Box::new(s)));
    }
}
