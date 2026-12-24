//! Windows, drawing and input routing.

use std::collections::{BTreeSet, HashMap};

use m2_vfs::Vfs;

use crate::draw::{DrawCmd, DrawList, Quad, TextureStore};
use crate::image::Image;
use crate::loc::Localization;
use crate::skin::{CellFill, Mirror, SetDef, Skin, SkinError, Tuv};
use crate::text::{self, Align as TextAlign};
use crate::widget::{BuildReport, Component, Rect, Value};
use crate::xml;

/// A loaded bitmap font: its page texture (VFS path in the store), glyph
/// rectangles for code page bytes 32..255 and the baseline.
#[derive(Debug, Clone)]
pub struct Font {
    pub texture: String,
    pub tuv: Tuv,
    pub baseline: f32,
}

impl Font {
    /// Glyph rectangle for a character, in base pixels. As in 0x7e19f0 the
    /// index is the code page byte minus 32, and control bytes use glyph 0
    /// (the space).
    pub fn glyph(&self, c: char) -> Option<[f32; 4]> {
        let b = xml::cp1252_byte(c).unwrap_or(b'?');
        self.tuv.rects.get((b as usize).saturating_sub(32)).copied()
    }

    /// Glyph width as 0x7e19f0 computes it: the rectangle's width in
    /// texture coordinates times the page width, truncated. The executable
    /// keeps the rectangles as texture coordinates, so this is done in
    /// single precision.
    pub fn glyph_width(&self, c: char) -> i32 {
        let bw = self.tuv.base.0;
        self.glyph(c).map_or(0, |g| ((g[2] / bw - g[0] / bw) * bw) as i32)
    }

    /// Pen advance: glyph width plus the component's kerning (0x7e1ae0).
    pub fn advance(&self, c: char, kerning: i32) -> f32 {
        (self.glyph_width(c) + kerning) as f32
    }

    pub fn line_height(&self) -> f32 {
        self.tuv.rects.first().map_or(0.0, |g| g[3] - g[1])
    }

    /// The font's tallest glyph, Font+0x28 (the Font constructor 0x7e1c00
    /// keeps the largest `round((v1 - v0) * base)` of its glyphs) [O]. A
    /// plain (not `formatted_mode`) text control steps from one line to
    /// the next by this plus `spacing` (0x7c6b80: `y += spacing +
    /// font+0x28`) [O]; `minion_paragraph` has 17 px cells but a 23 px `|`.
    pub fn max_height(&self) -> f32 {
        self.tuv.rects.iter().map(|g| (g[3] - g[1]).round()).fold(0.0, f32::max)
    }
}

/// One window built from its layout.
#[derive(Debug, Clone)]
pub struct Window {
    pub name: String,
    pub path: String,
    pub root: Component,
    pub report: BuildReport,
    pub input: InputState,
}

/// Mouse buttons the interface reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Input fed to a window, in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    Move { x: i32, y: i32 },
    Down { x: i32, y: i32, button: MouseButton },
    Up { x: i32, y: i32, button: MouseButton },
}

/// What the interface asks the game to do.
#[derive(Debug, Clone, PartialEq)]
pub enum UiEvent {
    /// A message reached a component. `action` is the handler named in the
    /// component's `<events>` (for example `OpenCampaignMenuAction`).
    Message { component: String, message: String, action: Option<String> },
    /// Play an interface sound by its GUI name (`PUSH_BUTTON` is
    /// `sound/interface/gui_button/push_button.wav`).
    Sound(String),
}

/// Hover, press and focus, as paths of child indices from the root.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InputState {
    pub hover: Option<Vec<usize>>,
    pub pressed: Option<Vec<usize>>,
    pub focus: Option<Vec<usize>>,
    /// The component the left button went down on (the GUI manager's +0x38,
    /// set on a left press and cleared on a left release, 0x7942d0) [O].
    pub left_down: Option<Vec<usize>>,
    /// The component being dragged (+0x34) and the last mouse position the
    /// drag moved from (0xb5ac04/0xb5ac08) [O].
    pub drag: Option<(Vec<usize>, (i32, i32))>,
    /// The screen size of the last [`Window::layout`], to lay out again after
    /// a drag moved a panel.
    pub size: (i32, i32),
}

/// Visual state of a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonState {
    Normal,
    Highlight,
    Down,
    Disabled,
}

impl Window {
    /// Lay the window out for a screen size.
    pub fn layout(&mut self, width: i32, height: i32) {
        self.input.size = (width, height);
        self.root.layout((0, 0), (width, height), false);
    }

    /// Set a window variable through the link tables
    /// ([`Component::set_var`]).
    pub fn set_var(&mut self, alias: &str, value: Value) -> bool {
        self.root.set_var(alias, value)
    }

    pub fn component(&self, path: &[usize]) -> Option<&Component> {
        let mut c = &self.root;
        for &i in path {
            c = c.children.get(i)?;
        }
        Some(c)
    }

    fn component_mut(&mut self, path: &[usize]) -> Option<&mut Component> {
        let mut c = &mut self.root;
        for &i in path {
            c = c.children.get_mut(i)?;
        }
        Some(c)
    }

    /// Topmost visible component under a point that takes the mouse:
    /// children are tried last-drawn first, and components marked
    /// `transparent` or `mouse_transparent` let the mouse through.
    pub fn hit(&self, x: i32, y: i32) -> Option<Vec<usize>> {
        fn walk(c: &Component, x: i32, y: i32, path: &mut Vec<usize>) -> bool {
            if !c.visible() {
                return false;
            }
            for i in (0..c.children.len()).rev() {
                path.push(i);
                if walk(&c.children[i], x, y, path) {
                    return true;
                }
                path.pop();
            }
            c.client.contains(x, y) && !c.props.bool("transparent") && !c.props.bool("mouse_transparent")
        }
        let mut path = Vec::new();
        walk(&self.root, x, y, &mut path).then_some(path)
    }

    /// Give the keyboard focus to the first visible, active component that
    /// wants it and takes keys (`wants_focus`, not `keyboard_transparent`),
    /// in tree order. The real in-game menu opens with its first button
    /// highlighted this way [R]. Returns whether one was found.
    pub fn focus_first(&mut self) -> bool {
        fn walk(c: &Component, path: &mut Vec<usize>) -> bool {
            if !c.props.bool("visible") && c.props.get("visible").is_some() {
                return false;
            }
            if c.active() && c.props.bool("wants_focus") && !c.props.bool("keyboard_transparent") && !path.is_empty() {
                return true;
            }
            for (i, ch) in c.children.iter().enumerate() {
                path.push(i);
                if walk(ch, path) {
                    return true;
                }
                path.pop();
            }
            false
        }
        let mut path = Vec::new();
        let found = walk(&self.root, &mut path);
        self.input.focus = found.then_some(path);
        found
    }

    /// Tab (0x7942d0 → 0x793e10) [O]: the focus moves to the next
    /// component of the focus list that is itself `visible` and `active`,
    /// wrapping after the last; the list is every `wants_focus` component
    /// in tree order (0x7c0dd0: the component, then its children). With
    /// no focus the search starts at the first. Returns whether the focus
    /// moved.
    pub fn focus_next(&mut self) -> bool {
        fn walk(c: &Component, path: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, bool)>) {
            if c.props.bool("wants_focus") && !path.is_empty() {
                let ok = c.props.bool_or("visible", true) && c.active();
                out.push((path.clone(), ok));
            }
            for (i, ch) in c.children.iter().enumerate() {
                path.push(i);
                walk(ch, path, out);
                path.pop();
            }
        }
        let mut list = Vec::new();
        walk(&self.root, &mut Vec::new(), &mut list);
        let cur = self.input.focus.as_ref().and_then(|f| list.iter().position(|(p, _)| p == f));
        let n = list.len();
        let start = cur.map_or(0, |i| i + 1);
        for k in 0..n {
            let i = (start + k) % n;
            if Some(i) == cur {
                break;
            }
            if list[i].1 {
                self.input.focus = Some(list[i].0.clone());
                return true;
            }
        }
        false
    }

    /// Button look for a component given the input state.
    pub fn button_state(&self, path: &[usize]) -> ButtonState {
        let Some(c) = self.component(path) else { return ButtonState::Normal };
        if !c.active() {
            ButtonState::Disabled
        } else if self.input.pressed.as_deref() == Some(path) && self.input.hover.as_deref() == Some(path) {
            ButtonState::Down
        } else if self.input.hover.as_deref() == Some(path) || (c.props.bool("checkbox_mode") && c.props.bool("checked")) || (self.input.hover.is_none() && self.input.focus.as_deref() == Some(path) && c.props.bool("wants_focus") && !c.props.bool("keyboard_transparent")) {
            ButtonState::Highlight
        } else {
            ButtonState::Normal
        }
    }

    fn message(&self, path: &[usize], msg: &str, out: &mut Vec<UiEvent>) {
        if let Some(c) = self.component(path) {
            let action = c.events.iter().find(|(m, _)| m.eq_ignore_ascii_case(msg)).map(|(_, a)| a.clone());
            out.push(UiEvent::Message { component: c.name.clone(), message: msg.to_owned(), action });
        }
    }

    fn sound(&self, path: &[usize], prop: &str, out: &mut Vec<UiEvent>) {
        if let Some(c) = self.component(path) {
            let s = c.props.str(prop);
            if !s.is_empty() && c.active() {
                out.push(UiEvent::Sound(s));
            }
        }
    }

    /// The GUI manager's drag (0x7942d0) [O]. A mouse move while the left
    /// button is held on a component that was under the mouse and has
    /// `can_drag` begins a drag (0x7bb810: MT_BEGINDRAG, the mouse position
    /// kept). Every move then shifts the nearest component up from the
    /// dragged one whose `drag_std_process` is set (the dragged one itself
    /// included) by the mouse's travel, sets its `left` and `top` and sends
    /// MT_DRAG (0x7c04e0); the layout keeps a panel without `can_be_outside`
    /// inside its parent (0x7bd220). Releasing the left button ends it
    /// (0x7bb850: MT_ENDDRAG; the drop hook 0x7ba540 does nothing). While
    /// dragging nothing is under the mouse: the hover is left and no click
    /// follows the release. The game's own handler, PanelDragAction
    /// (vftable 0x8a0220, execute 0x5b3890), is empty. Returns whether the
    /// input was a drag's.
    fn drag_input(&mut self, input: Input, x: i32, y: i32, out: &mut Vec<UiEvent>) -> bool {
        if self.input.drag.is_none() {
            let Input::Move { .. } = input else { return false };
            let Some(c) = self.input.left_down.clone() else { return false };
            if self.input.hover.as_ref() != Some(&c) || !self.component(&c).is_some_and(|k| k.props.bool("can_drag")) {
                return false;
            }
            self.message(&c, "MT_BEGINDRAG", out);
            self.input.drag = Some((c, (x, y)));
        }
        let Some((c, last)) = self.input.drag.clone() else { return false };
        if let Some(old) = self.input.hover.take() {
            self.message(&old, "MT_MOUSEEXIT", out);
        }
        match input {
            Input::Up { button: MouseButton::Left, .. } => {
                self.message(&c, "MT_ENDDRAG", out);
                self.input.drag = None;
                self.input.left_down = None;
                self.input.pressed = None;
            }
            Input::Move { .. } => {
                let mut p = c.clone();
                loop {
                    if self.component(&p).is_some_and(|k| k.props.bool("drag_std_process")) {
                        if let Some(k) = self.component_mut(&p) {
                            let (l, t) = (k.props.int("left"), k.props.int("top"));
                            k.props.set("left", Value::Int(l - last.0 + x));
                            k.props.set("top", Value::Int(t - last.1 + y));
                        }
                        self.input.drag = Some((c.clone(), (x, y)));
                        let (w, h) = self.input.size;
                        self.root.layout((0, 0), (w, h), false);
                        break;
                    }
                    if p.pop().is_none() {
                        break;
                    }
                }
                self.message(&c, "MT_DRAG", out);
            }
            _ => {}
        }
        true
    }

    /// Route one input event: hover enter/exit, press, release and click
    /// messages with the component's handlers, and the button sounds.
    pub fn handle(&mut self, input: Input) -> Vec<UiEvent> {
        let mut out = Vec::new();
        let (x, y) = match input {
            Input::Move { x, y } | Input::Down { x, y, .. } | Input::Up { x, y, .. } => (x, y),
        };
        if self.drag_input(input, x, y, &mut out) {
            return out;
        }
        let hit = self.hit(x, y);
        if hit != self.input.hover {
            if let Some(old) = self.input.hover.clone() {
                self.message(&old, "MT_MOUSEEXIT", &mut out);
            }
            if let Some(new) = hit.clone() {
                self.message(&new, "MT_MOUSEENTER", &mut out);
                self.sound(&new, "mouse_enter_sound", &mut out);
            }
            self.input.hover = hit.clone();
        }
        match input {
            Input::Move { .. } => {
                if let Some(h) = &hit {
                    self.message(h, "MT_MOUSEMOVE", &mut out);
                }
            }
            Input::Down { button, .. } => {
                if let Some(h) = hit.clone() {
                    let m = match button {
                        MouseButton::Left => "MT_MOUSELDOWN",
                        MouseButton::Right => "MT_MOUSERDOWN",
                        MouseButton::Middle => "MT_MOUSEMDOWN",
                    };
                    self.message(&h, m, &mut out);
                    if button == MouseButton::Left {
                        self.sound(&h, "mouse_down_sound", &mut out);
                        if self.component(&h).is_some_and(|c| c.props.bool("wants_focus")) && self.input.focus.as_ref() != Some(&h) {
                            self.input.focus = Some(h.clone());
                            self.message(&h, "MT_SET_FOCUS", &mut out);
                        }
                    }
                    if button == MouseButton::Left {
                        self.input.left_down = Some(h.clone());
                    }
                    self.input.pressed = Some(h);
                }
            }
            Input::Up { button, .. } => {
                if button == MouseButton::Left {
                    self.input.left_down = None;
                }
                let pressed = self.input.pressed.take();
                if let Some(h) = &hit {
                    let (up, click) = match button {
                        MouseButton::Left => ("MT_MOUSELUP", "MT_MOUSELCLICK"),
                        MouseButton::Right => ("MT_MOUSERUP", "MT_MOUSERCLICK"),
                        MouseButton::Middle => ("MT_MOUSEMUP", "MT_MOUSEMCLICK"),
                    };
                    self.message(h, up, &mut out);
                    if pressed.as_ref() == Some(h) && self.component(h).is_some_and(Component::active) {
                        if button == MouseButton::Left {
                            if let Some(c) = self.component_mut(h) {
                                if c.props.bool("checkbox_mode") {
                                    let v = !c.props.bool("checked");
                                    c.props.set("checked", Value::Bool(v));
                                }
                            }
                        }
                        self.message(h, click, &mut out);
                    }
                }
            }
        }
        out
    }
}

/// Result of [`check_regions`].
#[derive(Debug, Default)]
pub struct RegionCheck {
    /// The screen size used: the root's saved region (roots are
    /// `AL_CLIENT`, so that was the editor's screen), else its width and
    /// height.
    pub size: (i32, i32),
    pub compared: usize,
    pub matched: usize,
    /// Mismatches inside a component the layout moved back into its
    /// parent: the editor stored those regions before that step.
    pub clamped: usize,
    /// Other mismatches: (name, laid out, saved).
    pub other: Vec<(String, Rect, Rect)>,
}

/// Lay a window out at the size it was saved at and compare every
/// component's client rectangle with the region the editor stored for it.
pub fn check_regions(win: &mut Window) -> RegionCheck {
    let size = match win.root.regions.first() {
        Some(r) => (r.w, r.h),
        None => (win.root.props.int("width"), win.root.props.int("height")),
    };
    win.layout(size.0, size.1);
    fn walk(c: &Component, under_clamp: bool, out: &mut RegionCheck) {
        let under_clamp = under_clamp || c.clamped;
        if let Some(r) = c.regions.first() {
            out.compared += 1;
            if *r == c.client {
                out.matched += 1;
            } else if under_clamp {
                out.clamped += 1;
            } else {
                out.other.push((c.name.clone(), c.client, *r));
            }
        }
        for ch in &c.children {
            walk(ch, under_clamp, out);
        }
    }
    let mut out = RegionCheck { size, ..Default::default() };
    walk(&win.root, false, &mut out);
    out
}

/// Interface state shared by all windows: skin, strings and decoded
/// textures.
pub struct Gui {
    pub skin: Skin,
    pub loc: Localization,
    pub store: TextureStore,
    tuvs: HashMap<String, Option<Tuv>>,
    fonts: HashMap<String, Option<Font>>,
    /// Resources a draw could not find (`texture NAME`, `font NAME`...).
    pub missing: BTreeSet<String>,
    /// The interface clock (ms) show/hide effects run on.
    clock: f64,
    /// Effects take time only once the game advances the clock
    /// ([`Gui::advance`]); until then (tests, `--shot`) they complete at
    /// once, so shots stay deterministic.
    timed: bool,
}

impl Gui {
    /// Load the skin and the localized strings.
    pub fn load(vfs: &Vfs) -> Result<Gui, SkinError> {
        let skin = Skin::load(vfs)?;
        let loc = Localization::load(vfs)?;
        Ok(Gui { skin, loc, store: TextureStore::default(), tuvs: HashMap::new(), fonts: HashMap::new(), missing: BTreeSet::new(), clock: 0.0, timed: false })
    }

    /// Build a window by registry name (`MENU_MAIN`) or layout path.
    pub fn window(&self, vfs: &Vfs, name: &str) -> Result<Window, SkinError> {
        let path = match self.skin.window_path(name) {
            Some(p) => p.to_owned(),
            None => m2_vfs::normalize(name),
        };
        let mut data = vfs.read(&path).map_err(|e| SkinError::Vfs(path.clone(), e))?;
        // m2online (the original's online patch) writes generated layouts
        // over the game's into resource.mod, marked on their first lines:
        // the game's own layout is the last version without the mark.
        if is_generated(&data) {
            if let Some(own) = vfs.read_all(&path).ok().and_then(|v| v.into_iter().rev().find(|d| !is_generated(d))) {
                data = own;
            }
        }
        let doc = xml::parse(&data).map_err(|e| SkinError::Xml(path.clone(), e))?;
        let top = if doc.name.eq_ignore_ascii_case("Root") { doc.children.first().cloned().unwrap_or_default() } else { doc };
        let mut report = BuildReport::default();
        let root = Component::build(&top, &self.skin, &mut report);
        Ok(Window { name: name.to_ascii_uppercase(), path, root, report, input: InputState::default() })
    }

    fn load_image(&mut self, vfs: &Vfs, path: &str) -> bool {
        if self.store.images.contains_key(path) {
            return true;
        }
        match vfs.read(path).ok().and_then(|d| Image::decode(&d).ok()) {
            Some(img) => {
                self.store.images.insert(path.to_owned(), img);
                true
            }
            None => {
                self.missing.insert(format!("image {path}"));
                false
            }
        }
    }

    fn load_tuv(&mut self, vfs: &Vfs, path: &str) -> Option<Tuv> {
        if let Some(t) = self.tuvs.get(path) {
            return t.clone();
        }
        let t = vfs.read(path).ok().and_then(|d| Tuv::parse(&xml::decode(&d)).ok());
        if t.is_none() {
            self.missing.insert(format!("tuv {path}"));
        }
        self.tuvs.insert(path.to_owned(), t.clone());
        t
    }

    /// Texture file by `textures.xml` name: the image path in the store and
    /// its rectangle table.
    pub fn texture_file(&mut self, vfs: &Vfs, name: &str) -> Option<(String, Tuv)> {
        let Some(tf) = self.skin.textures.get(&name.to_ascii_uppercase()).cloned() else {
            self.missing.insert(format!("texture file {name}"));
            return None;
        };
        let tex = self.skin.resolve(vfs, &tf.tex_file);
        let tuv = self.skin.resolve(vfs, &tf.tuv_file);
        let (Some(tex), Some(tuv)) = (tex, tuv) else {
            self.missing.insert(format!("texture file {name} ({} / {})", tf.tex_file, tf.tuv_file));
            return None;
        };
        if !self.load_image(vfs, &tex) {
            return None;
        }
        Some((tex, self.load_tuv(vfs, &tuv)?))
    }

    /// Font by `fonts.xml` name.
    pub fn font(&mut self, vfs: &Vfs, name: &str) -> Option<Font> {
        let key = name.trim().to_ascii_uppercase();
        if let Some(f) = self.fonts.get(&key) {
            return f.clone();
        }
        let f = (|| {
            let def = self.skin.fonts.get(&key)?.clone();
            let tex = self.skin.resolve(vfs, &def.file.tex_file)?;
            let tuv = self.skin.resolve(vfs, &def.file.tuv_file)?;
            if !self.load_image(vfs, &tex) {
                return None;
            }
            Some(Font { texture: tex, tuv: self.load_tuv(vfs, &tuv)?, baseline: def.baseline })
        })();
        if f.is_none() {
            self.missing.insert(format!("font {name}"));
        }
        self.fonts.insert(key, f.clone());
        f
    }

    fn color(&mut self, name: &str) -> u32 {
        match self.skin.color(name) {
            Some(c) => c,
            None => {
                self.missing.insert(format!("color {name}"));
                0xFFFF_FFFF
            }
        }
    }

    /// Draw list for a laid-out window.
    /// Advance the interface clock by `ms` (once per shown frame): from
    /// the first call on, show/hide effects take their `effect_time`.
    pub fn advance(&mut self, ms: u32) {
        self.timed = true;
        self.clock += ms as f64;
    }

    /// The show/hide effect of `c` this draw (0x7bd220 → StartEffect
    /// 0x7bc590): when `visible` changed since the last draw and the
    /// component has `effect_enabled`, a FADE of `effect_time` ms (1000 by
    /// default, 0x7ba6d0) starts: alpha elapsed / time when shown, the
    /// reverse when hidden, the component drawn until it ends. Returns the
    /// alpha while a fade runs. [gap] other effect types (SCROLL_*) are
    /// shown or hidden at once.
    fn effect_alpha(&self, c: &Component, vis: bool) -> Option<f32> {
        let mut fx = c.fx.get();
        let prev = fx.seen.replace(vis);
        if self.timed && prev.is_some_and(|p| p != vis) && c.props.bool("effect_enabled") {
            let len = c.props.get("effect_time").map_or(1000, |v| v.as_int()).max(0) as f64;
            let kind = c.props.get("effect_type").map(|v| v.as_str().to_ascii_uppercase()).unwrap_or_else(|| "FADE".into());
            if kind == "FADE" && len > 0.0 {
                fx.active = true;
                fx.showing = vis;
                fx.start = self.clock;
                fx.len = len;
            } else {
                fx.active = false;
            }
        }
        let a = if fx.active {
            let k = ((self.clock - fx.start) / fx.len).clamp(0.0, 1.0) as f32;
            if k >= 1.0 {
                fx.active = false;
                None
            } else {
                Some(if fx.showing { k } else { 1.0 - k })
            }
        } else {
            None
        };
        c.fx.set(fx);
        a
    }

    pub fn draw(&mut self, vfs: &Vfs, win: &Window, screen: (i32, i32)) -> DrawList {
        let mut list = DrawList::default();
        let clip = Rect { x: 0, y: 0, w: screen.0, h: screen.1 };
        let mut path = Vec::new();
        self.draw_component(vfs, win, &win.root, &mut path, clip, &mut list);
        list
    }

    fn draw_component(&mut self, vfs: &Vfs, win: &Window, c: &Component, path: &mut Vec<usize>, clip: Rect, list: &mut DrawList) {
        let vis = c.visible();
        let fade = self.effect_alpha(c, vis);
        if !vis && fade.is_none() {
            return;
        }
        let first = list.cmds.len();
        self.draw_component_body(vfs, win, c, path, clip, list);
        if let Some(a) = fade {
            for cmd in &mut list.cmds[first..] {
                match cmd {
                    DrawCmd::Quad(q) => q.color = scale_alpha(q.color, a),
                    DrawCmd::Fill { color, .. } => *color = scale_alpha(*color, a),
                    DrawCmd::Image { .. } => {}
                }
            }
        }
    }

    fn draw_component_body(&mut self, vfs: &Vfs, win: &Window, c: &Component, path: &mut Vec<usize>, clip: Rect, list: &mut DrawList) {
        let kind = c.kind.to_ascii_uppercase();
        let is_button = kind.starts_with("BUTTON");
        let state = if is_button { win.button_state(path) } else { ButtonState::Normal };
        let mut tex = c.props.str("texture");
        if is_button {
            let alt = match state {
                ButtonState::Highlight => c.props.str("highlight_texture"),
                ButtonState::Down => c.props.str("down_texture"),
                ButtonState::Disabled => c.props.str("disabled_texture"),
                ButtonState::Normal => String::new(),
            };
            if !alt.is_empty() {
                tex = alt;
            }
        }
        if !tex.trim().is_empty() {
            let color = self.color(&c.props.str("color"));
            self.draw_texture(vfs, tex.trim(), c.frame, color, clip, list);
        }
        if kind == "PROGRESSBAR" {
            self.draw_progress(vfs, c, clip, list);
        }
        if kind == "OPTIONSSLIDER" || kind == "COUNTER" {
            self.draw_value_control(vfs, c, &kind, clip, list);
        }
        if is_button {
            let icon = c.props.str("icon_texture");
            if !icon.trim().is_empty() {
                self.draw_texture(vfs, icon.trim(), c.client, 0xFFFF_FFFF, clip, list);
            }
        }
        let (text, font, color) = if is_button {
            let st = match state {
                ButtonState::Normal => "normal",
                ButtonState::Highlight => "highlight",
                ButtonState::Down => "down",
                ButtonState::Disabled => "disabled",
            };
            (c.props.str("text"), c.props.str(&format!("label_{st}_font")), c.props.str(&format!("label_{st}_color")))
        } else {
            (c.props.str("caption"), c.props.str("font"), c.props.str("font_color"))
        };
        if !text.is_empty() && !font.is_empty() {
            let shown = self.loc.resolve(&text).to_owned();
            let color = self.color(&color);
            let formatted = c.props.bool("formatted_mode");
            let opts = text::Options {
                // A plain TAL_LEFT gives way to the engine's TAL_WIDTH.
                align: match TextAlign::parse(&c.props.str("text_align")) {
                    TextAlign::Left if formatted && !is_button => TextAlign::Width,
                    a => a,
                },
                formatted: formatted && !is_button,
                dx: c.props.int("text_dx"),
                dy: c.props.int("text_dy"),
                kerning: c.props.int("kerning"),
                spacing: c.props.int("spacing"),
                wrap: c.props.bool("word_wrap"),
                underline: c.props.bool("underline"),
            };
            // A ScrollText shows its text inside its own rectangle, moved
            // up by `current_slider_pos` [I].
            let (tr, tclip) = if kind == "SCROLLTEXT" {
                let r = c.client;
                (Rect { y: r.y - c.props.int("current_slider_pos"), h: r.h + c.props.int("current_slider_pos"), ..r }, clip.intersect(&r))
            } else {
                (c.client, clip)
            };
            self.draw_text(vfs, &shown, &font, color, tr, &opts, tclip, list);
        }
        if kind == "EDIT" {
            self.draw_edit_marks(vfs, c, &text, &font, clip, list);
        }
        let inner = if c.props.bool("clip") { clip.intersect(&c.client) } else { clip };
        for (i, child) in c.children.iter().enumerate() {
            path.push(i);
            self.draw_component(vfs, win, child, path, inner, list);
            path.pop();
        }
    }

    /// An `Edit`'s selection and caret (0x7cd2f0) [O]: both stand on the
    /// client's bottom and are the font's tallest glyph high (Font+0x28).
    /// With all selected (+0x190c) a `selection_color` fill at alpha 0x80
    /// covers the text; otherwise the caret, a fill a quarter as wide as
    /// the font's widest capital `A`..`Y` (0x7e1aa0), stands after the
    /// text up to the cursor (+0x18ec, 0x7ce270) and blinks every
    /// `inputCursorBlinkTime` (0.6 s, settings.xml `Mouse`, read by
    /// 0x78dd50) while the box has the focus. The port's owner sets
    /// `caret` (-1 for none) and `select_all` (`edit::EditLine::show`).
    /// [I] the caret's colour is `font_color`; the blink runs on the
    /// interface clock from 0 and is steady without it (shots).
    fn draw_edit_marks(&mut self, vfs: &Vfs, c: &Component, text: &str, font: &str, clip: Rect, list: &mut DrawList) {
        let caret = c.props.get("caret").map_or(-1, Value::as_int);
        let select = c.props.bool("select_all");
        if caret < 0 && !select {
            return;
        }
        let Some(f) = self.font(vfs, font) else { return };
        let kerning = c.props.int("kerning");
        let r = c.client;
        let bottom = (r.y + r.h) as f32;
        let top = bottom - f.max_height();
        let width = |s: &str| s.chars().map(|ch| f.advance(ch, kerning)).sum::<f32>();
        if select && !text.is_empty() {
            let color = (self.color(&c.props.str("selection_color")) & 0x00FF_FFFF) | 0x8000_0000;
            list.cmds.push(DrawCmd::Fill { dst: [r.x as f32, top, r.x as f32 + width(text), bottom], color, clip });
            return;
        }
        let on = !self.timed || (self.clock / 600.0) as i64 % 2 == 0;
        if caret < 0 || !on {
            return;
        }
        let before: String = text.chars().take(caret as usize).collect();
        let x = r.x as f32 + width(&before);
        let widest = ('A'..'Z').map(|ch| f.glyph_width(ch)).max().unwrap_or(0);
        let color = self.color(&c.props.str("font_color"));
        list.cmds.push(DrawCmd::Fill { dst: [x, top, x + (widest / 4) as f32, bottom], color, clip });
    }

    /// A `ProgressBar`'s bar and frame over its background (GUI::ProgressBar,
    /// docs/hud.md): `value` 0..100 (clamped, 0x7e9c80) of the client width
    /// less `bar_hspace` on each side, `bar_vspace` off the top and bottom,
    /// from the right with `inversed_progress`; `texture_bar` tinted
    /// `color & bar_color`, then `texture_frame` tinted `color` over the
    /// whole frame. GUI::ProgressBar 0x7e9da0 gives its "bar" child the
    /// bitwise AND of the two parsed colours (`and eax, edi` at 0x7e9f5d)
    /// and its "bar_frame" child the plain `color`, so FUCHSIA is no
    /// colour key: it only drops the green channel.
    fn draw_progress(&mut self, vfs: &Vfs, c: &Component, clip: Rect, list: &mut DrawList) {
        let r = progress_rect(c);
        let base = match c.props.str("color").trim() {
            "" => 0xFFFF_FFFF,
            s => self.color(s),
        };
        let bar = c.props.str("texture_bar");
        if r.w > 0 && r.h > 0 && !bar.trim().is_empty() {
            let tint = match c.props.str("bar_color").trim() {
                "" => 0xFFFF_FFFF,
                s => self.color(s),
            };
            self.draw_texture(vfs, bar.trim(), r, base & tint, clip, list);
        }
        let frame = c.props.str("texture_frame");
        if !frame.trim().is_empty() {
            self.draw_texture(vfs, frame.trim(), c.frame, base, clip, list);
        }
    }

    /// An `OptionsSlider` or `Counter` over its background (see
    /// `controls`): the two buttons, then the slider's dents and truck or
    /// the counter's value text.
    fn draw_value_control(&mut self, vfs: &Vfs, c: &Component, kind: &str, clip: Rect, list: &mut DrawList) {
        let (dec, inc) = crate::controls::control_buttons(c);
        let pre = if kind == "COUNTER" { "cn" } else { "sb" };
        for (r, k) in [(dec, "dec"), (inc, "inc")] {
            let t = c.props.str(&format!("{pre}_button_{k}_texture"));
            if !t.trim().is_empty() {
                self.draw_texture(vfs, t.trim(), r, 0xFFFF_FFFF, clip, list);
            }
        }
        if kind == "COUNTER" {
            let v = c.props.str("value");
            let shown = self.loc.resolve(&v).to_owned();
            let font = c.props.str("text_font");
            let color = self.color(&c.props.str("text_font_color"));
            let opts = text::Options { align: TextAlign::parse(&c.props.str("text_align")), dy: c.props.int("text_dy"), ..Default::default() };
            let r = Rect { x: dec.x + dec.w, y: c.client.y, w: (inc.x - dec.x - dec.w).max(0), h: c.client.h };
            if !font.is_empty() {
                self.draw_text(vfs, &shown, &font, color, r, &opts, clip, list);
            }
            return;
        }
        let vals = crate::controls::slider_values(c);
        let t = crate::controls::slider_track(c);
        let cur = c.props.int("value");
        let at = vals.iter().enumerate().min_by_key(|(_, v)| (**v - cur).abs()).map_or(0, |(i, _)| i);
        let dent = c.props.str("texture_dent");
        let truck = c.props.str("texture_truck");
        let size = |g: &mut Gui, name: &str| g.unit_size(vfs, name).unwrap_or((8, c.client.h));
        if !dent.trim().is_empty() {
            let (dw, dh) = size(self, dent.trim());
            // Inner options only: the real Options window shows no dent at
            // the first and last stops (docs/visual-compare.md).
            for i in 1..vals.len().saturating_sub(1) {
                let x = crate::controls::slider_x(t, i, vals.len());
                let y = c.client.y + (c.client.h - dh) / 2 + c.props.int("dent_vpos");
                self.draw_texture(vfs, dent.trim(), Rect { x: x - dw / 2, y, w: dw, h: dh }, 0xFFFF_FFFF, clip, list);
            }
        }
        if !truck.trim().is_empty() {
            let (tw, th) = size(self, truck.trim());
            let x = crate::controls::slider_x(t, at, vals.len());
            let y = c.client.y + (c.client.h - th) / 2 + c.props.int("truck_vpos");
            self.draw_texture(vfs, truck.trim(), Rect { x: x - tw / 2, y, w: tw, h: th }, 0xFFFF_FFFF, clip, list);
        }
    }

    /// Native pixel size of a texture unit (its tuv rectangle).
    pub fn unit_size(&mut self, vfs: &Vfs, name: &str) -> Option<(i32, i32)> {
        let unit = self.skin.units.get(&name.to_ascii_uppercase()).cloned()?;
        let r = self.texture_file(vfs, &unit.file)?.1.rects.get(unit.tuv).copied()?;
        Some(((r[2] - r[0]) as i32, (r[3] - r[1]) as i32))
    }

    /// Draw a whole image file from the packs (a `.dds`) over `dst`.
    pub fn draw_image_file(&mut self, vfs: &Vfs, path: &str, dst: [f32; 4], color: u32, clip: Rect, list: &mut DrawList) {
        if self.load_image(vfs, path) {
            list.cmds.push(DrawCmd::Quad(Quad { texture: path.to_owned(), uv: [0.0, 0.0, 1.0, 1.0], dst, color, filtering: true, clip }));
        }
    }

    /// Draw a named texture (set, unit or whole file) over a rectangle.
    pub fn draw_texture(&mut self, vfs: &Vfs, name: &str, r: Rect, color: u32, clip: Rect, list: &mut DrawList) {
        let key = name.to_ascii_uppercase();
        if let Some(set) = self.skin.sets.get(&key).cloned() {
            let Some((tex, tuv)) = self.texture_file(vfs, &set.file) else { return };
            self.draw_set(&set, &tex, &tuv, r, color, clip, list);
        } else if let Some(unit) = self.skin.units.get(&key).cloned() {
            let Some((tex, tuv)) = self.texture_file(vfs, &unit.file) else { return };
            let Some(src) = tuv.rects.get(unit.tuv).copied() else {
                self.missing.insert(format!("tuv entry {} of {}", unit.tuv, unit.file));
                return;
            };
            let dst = if unit.stretch { r } else { Rect { x: r.x, y: r.y, w: (src[2] - src[0]) as i32, h: (src[3] - src[1]) as i32 } };
            push_quad(list, &tex, &tuv, src, unit.mirror, dst_f(dst), color, unit.filtering, clip);
        } else if self.skin.textures.contains_key(&key) {
            let Some((tex, tuv)) = self.texture_file(vfs, name) else { return };
            let src = [0.0, 0.0, tuv.base.0, tuv.base.1];
            push_quad(list, &tex, &tuv, src, Mirror::default(), dst_f(r), color, true, clip);
        } else {
            self.missing.insert(format!("texture {name}"));
        }
    }

    /// Lay a texture set's grid over a rectangle (0x799520).
    #[allow(clippy::too_many_arguments)]
    fn draw_set(&self, set: &SetDef, tex: &str, tuv: &Tuv, r: Rect, color: u32, clip: Rect, list: &mut DrawList) {
        let widths = SetDef::split(&set.cols, r.w as f32);
        let heights = SetDef::split(&set.rows, r.h as f32);
        let mut y = r.y as f32;
        for (ri, h) in heights.iter().enumerate() {
            let mut x = r.x as f32;
            for (ci, w) in widths.iter().enumerate() {
                let Some(cell) = set.cells.get(ri * set.cols.len() + ci) else { continue };
                let dst = [x, y, x + w, y + h];
                // A cell without a rectangle is built but flagged at +0x40,
                // and the submit loop (0x799ea0) skips flagged quads.
                let Some(src) = cell.tuv.and_then(|i| tuv.rects.get(i)).copied() else {
                    x += w;
                    continue;
                };
                match cell.fill {
                    CellFill::Simple => push_quad(list, tex, tuv, src, cell.mirror, dst, color, cell.filtering, clip),
                    CellFill::Tiling | CellFill::MirrorTiling => {
                        let (tw, th) = (src[2] - src[0], src[3] - src[1]);
                        if tw <= 0.0 || th <= 0.0 {
                            continue;
                        }
                        let mut ty = 0;
                        let mut py = y;
                        while py < y + h - 0.01 {
                            let ch = (y + h - py).min(th);
                            let mut tx = 0;
                            let mut px = x;
                            while px < x + w - 0.01 {
                                let cw = (x + w - px).min(tw);
                                let mut m = cell.mirror;
                                if cell.fill == CellFill::MirrorTiling {
                                    m.horizontal ^= tx % 2 == 1;
                                    m.vertical ^= ty % 2 == 1;
                                }
                                // Crop the last copy rather than squeeze it.
                                let s = [src[0], src[1], src[0] + cw, src[1] + ch];
                                push_quad(list, tex, tuv, s, m, [px, py, px + cw, py + ch], color, cell.filtering, clip);
                                px += tw;
                                tx += 1;
                            }
                            py += th;
                            ty += 1;
                        }
                    }
                }
                x += w;
            }
            y += h;
        }
    }

    /// Height of a label's caption laid out in its own width (the
    /// ScrollText "height" the credits window reads, 0x62ae10).
    pub fn caption_height(&mut self, vfs: &Vfs, c: &Component) -> i32 {
        let font = c.props.str("font");
        let shown = self.loc.resolve(&c.props.str("caption")).to_owned();
        if shown.is_empty() || font.is_empty() {
            return 0;
        }
        for p in text::parse_tagged(&shown, &font, 0xffff_ffff, &self.skin) {
            if let text::Piece::Run(run) = p {
                self.font(vfs, &run.font);
            }
        }
        self.text_height(c)
    }

    /// The mouse wheel over a `ScrollText` (GUI::ScrollText 0x795680 and
    /// its ScrollBar child +0x18b4) [O exe decompile-all]. The label's
    /// vertical offset (+0x1860, `current_slider_pos`) is the bar's
    /// position in pixels (0x795750 → 0x7c6000); the bar's `size` is the
    /// text's height less the box's (0x795d10), so the offset runs 0..that.
    /// A notch moves the bar's target by 5 × `wheel_size` (ScrollText
    /// layouts give 5, the ScrollBar default is 25), up for a forward notch
    /// (0x7e0330). Returns whether a ScrollText under (x, y) moved. [gap]
    /// the bar moves to its target at once (the game's glide from +0x108 to
    /// +0x118 was not traced), and the bar itself is not drawn.
    pub fn wheel_scroll_text(&mut self, vfs: &Vfs, win: &mut Window, x: i32, y: i32, notches: i32) -> bool {
        fn find(c: &Component, x: i32, y: i32, path: &mut Vec<usize>, best: &mut Option<Vec<usize>>) {
            if c.props.get("visible").is_some() && !c.props.bool("visible") {
                return;
            }
            if c.kind.eq_ignore_ascii_case("ScrollText") && c.client.contains(x, y) {
                *best = Some(path.clone());
            }
            for (i, ch) in c.children.iter().enumerate() {
                path.push(i);
                find(ch, x, y, path, best);
                path.pop();
            }
        }
        let mut best = None;
        find(&win.root, x, y, &mut Vec::new(), &mut best);
        match best {
            Some(path) => self.scroll_text_by(vfs, win, &path, notches),
            None => false,
        }
    }

    /// [`Gui::wheel_scroll_text`] for the hovered component: the nearest
    /// `ScrollText` at or above it.
    pub fn wheel_scroll_hovered(&mut self, vfs: &Vfs, win: &mut Window, notches: i32) -> bool {
        let Some(mut path) = win.input.hover.clone() else { return false };
        loop {
            if win.component(&path).is_some_and(|c| c.kind.eq_ignore_ascii_case("ScrollText")) {
                return self.scroll_text_by(vfs, win, &path, notches);
            }
            if path.pop().is_none() {
                return false;
            }
        }
    }

    fn scroll_text_by(&mut self, vfs: &Vfs, win: &mut Window, path: &[usize], notches: i32) -> bool {
        let Some(c) = win.component(path) else { return false };
        let max = (self.caption_height(vfs, c) - c.client.h).max(0);
        let wheel = match c.props.get("wheel_size") {
            Some(v) => v.as_int(),
            None => 25,
        };
        let Some(c) = win.component_mut(path) else { return false };
        let old = c.props.int("current_slider_pos");
        let new = (old - notches * 5 * wheel).clamp(0, max);
        c.props.set("current_slider_pos", Value::Int(new));
        new != old
    }

    /// [`Gui::caption_height`] with the fonts loaded so far only (a font
    /// not drawn yet counts as missing).
    pub fn text_height(&self, c: &Component) -> i32 {
        let font = c.props.str("font");
        let shown = self.loc.resolve(&c.props.str("caption")).to_owned();
        if shown.is_empty() || font.is_empty() {
            return 0;
        }
        let formatted = c.props.bool("formatted_mode");
        let o = text::Options {
            align: match TextAlign::parse(&c.props.str("text_align")) {
                TextAlign::Left if formatted => TextAlign::Width,
                a => a,
            },
            formatted,
            dx: c.props.int("text_dx"),
            dy: c.props.int("text_dy"),
            kerning: c.props.int("kerning"),
            spacing: c.props.int("spacing"),
            wrap: c.props.bool("word_wrap"),
            underline: false,
        };
        let runs = text::parse_tagged(&shown, &font, 0xffff_ffff, &self.skin);
        let mut fonts: HashMap<String, Font> = HashMap::new();
        for p in &runs {
            if let text::Piece::Run(run) = p {
                let key = run.font.trim().to_ascii_uppercase();
                if let Some(Some(f)) = self.fonts.get(&key) {
                    fonts.insert(run.font.to_ascii_uppercase(), f.clone());
                }
            }
        }
        let lines = text::layout(&runs, &fonts, &o, c.client.w as f32);
        let line_h = |l: &text::Line| {
            l.runs
                .iter()
                .filter_map(|run| fonts.get(&run.font.to_ascii_uppercase()).map(|f| (run, f)))
                .map(|(run, f)| if formatted { run.text.chars().filter_map(|ch| f.glyph(ch)).map(|g| g[3] - g[1]).fold(f.line_height(), f32::max) } else { f.line_height() })
                .fold(0.0f32, f32::max)
        };
        let step = |l: &text::Line| if formatted { line_h(l) } else { plain_step(l, &fonts) };
        let n = lines.len();
        lines.iter().enumerate().map(|(i, l)| if i + 1 < n { step(l) } else { line_h(l) } + o.spacing as f32 + l.after).sum::<f32>().ceil() as i32
    }

    /// Draw text with a bitmap font inside a rectangle.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(&mut self, vfs: &Vfs, s: &str, font: &str, color: u32, r: Rect, o: &text::Options, clip: Rect, list: &mut DrawList) {
        let runs = text::parse_tagged(s, font, color, &self.skin);
        let mut fonts: HashMap<String, Font> = HashMap::new();
        for p in &runs {
            if let text::Piece::Run(run) = p {
                if let Some(f) = self.font(vfs, &run.font) {
                    fonts.insert(run.font.to_ascii_uppercase(), f);
                }
            }
        }
        let lines = text::layout(&runs, &fonts, o, r.w as f32);
        let formatted = o.formatted;
        let line_h = |l: &text::Line| {
            l.runs
                .iter()
                .filter_map(|run| fonts.get(&run.font.to_ascii_uppercase()).map(|f| (run, f)))
                .map(|(run, f)| {
                    if formatted {
                        run.text.chars().filter_map(|ch| f.glyph(ch)).map(|g| g[3] - g[1]).fold(f.line_height(), f32::max)
                    } else {
                        f.line_height()
                    }
                })
                .fold(0.0f32, f32::max)
        };
        // A plain text steps by the font's tallest glyph (0x7c6b80) [O]; the
        // last line counts its own height for the alignment, so one line
        // sits as before [I].
        let step = |l: &text::Line| if formatted { line_h(l) } else { plain_step(l, &fonts) };
        let n = lines.len();
        let total: f32 = lines.iter().enumerate().map(|(i, l)| if i + 1 < n { step(l) } else { line_h(l) } + o.spacing as f32 + l.after).sum();
        let mut y = r.y as f32 + o.dy as f32;
        if o.align.vcenter() {
            y = r.y as f32 + ((r.h as f32 - total) / 2.0).floor() + o.dy as f32;
        } else if o.align == TextAlign::Bottom {
            y = (r.y + r.h) as f32 - total + o.dy as f32;
        }
        for l in &lines {
            let width = text::line_width(l, &fonts, o.kerning);
            let mut x = r.x as f32 + o.dx as f32 + l.indent;
            // Start of the line as 0x7c5e70 sets it: TAL_RIGHT and
            // TAL_CENTER use integer arithmetic (the centre division
            // truncates toward zero); TAL_WIDTH widens the spaces of a
            // wrapped line so that it fills the box.
            let mut space: Option<f32> = None;
            match l.align.unwrap_or(o.align) {
                TextAlign::Right => x += (r.w - width as i32) as f32,
                TextAlign::Center | TextAlign::VhCenter => x += ((r.w - width as i32) / 2) as f32,
                TextAlign::Width if l.wrapped => {
                    let n = l.runs.iter().map(|run| run.text.chars().filter(|&c| c == ' ').count()).sum::<usize>() as i32;
                    let sw = l.runs.iter().find_map(|run| fonts.get(&run.font.to_ascii_uppercase())).map_or(0, |f| f.glyph_width(' '));
                    if n > 0 {
                        space = Some(((r.w + sw * n - width as i32) / n) as f32);
                    }
                }
                _ => {}
            }
            let lh = line_h(l);
            for run in &l.runs {
                let Some(f) = fonts.get(&run.font.to_ascii_uppercase()) else { continue };
                let tex = f.texture.clone();
                let start = x;
                for ch in run.text.chars() {
                    let Some(g) = f.glyph(ch) else { continue };
                    if let (' ', Some(sp)) = (ch, space) {
                        x += sp + run.kerning(o.kerning) as f32;
                        continue;
                    }
                    let (gw, gh) = (g[2] - g[0], g[3] - g[1]);
                    push_quad(list, &tex, &f.tuv, g, Mirror::default(), [x, y, x + gw, y + gh], run.color, false, clip);
                    x += f.advance(ch, run.kerning(o.kerning));
                }
                if o.underline {
                    let uy = y + lh - f.baseline;
                    list.cmds.push(DrawCmd::Fill { dst: [start, uy, x, uy + 1.0], color: run.color, clip });
                }
            }
            y += step(l) + o.spacing as f32 + l.after;
        }
    }
}

/// The step from a plain text's line to the next: the tallest glyph of
/// its fonts (Font+0x28, 0x7c6b80) [O].
fn plain_step(l: &text::Line, fonts: &HashMap<String, Font>) -> f32 {
    l.runs.iter().filter_map(|run| fonts.get(&run.font.to_ascii_uppercase())).map(Font::max_height).fold(0.0f32, f32::max)
}

/// The filled part of a laid-out `ProgressBar` (0x7ea150 [R]: the inner
/// width is the width less twice `bar_hspace`, the fill `value` / 100 of
/// it; the vertical inset `bar_vspace` [I]).
pub fn progress_rect(c: &Component) -> Rect {
    let v = c.props.int("value").clamp(0, 100);
    let hs = c.props.int("bar_hspace").max(0);
    let vs = c.props.int("bar_vspace").max(0);
    let r = c.client;
    let inner = (r.w - 2 * hs).max(0);
    let w = inner * v / 100;
    let x = if c.props.bool("inversed_progress") { r.x + hs + inner - w } else { r.x + hs };
    Rect { x, y: r.y + vs, w, h: (r.h - 2 * vs).max(0) }
}

fn dst_f(r: Rect) -> [f32; 4] {
    [r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32]
}

/// Push a quad sampling `src` (base pixels of the tuv) of a texture.
#[allow(clippy::too_many_arguments)]
fn push_quad(list: &mut DrawList, tex: &str, tuv: &Tuv, src: [f32; 4], m: Mirror, dst: [f32; 4], color: u32, filtering: bool, clip: Rect) {
    let (bw, bh) = tuv.base;
    let mut uv = [src[0] / bw, src[1] / bh, src[2] / bw, src[3] / bh];
    if m.horizontal {
        uv.swap(0, 2);
    }
    if m.vertical {
        uv.swap(1, 3);
    }
    list.cmds.push(DrawCmd::Quad(Quad { texture: tex.to_owned(), uv, dst, color, filtering, clip }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> Font {
        // Glyph i spans x = 3i .. 3i + 2 + (i % 2) on a 256-pixel page.
        let rects = (0..224).map(|i| [3.0 * i as f32, 0.0, 3.0 * i as f32 + 2.0 + (i % 2) as f32, 12.0]).collect();
        Font { texture: "t".into(), tuv: Tuv { base: (256.0, 256.0), rects }, baseline: 3.0 }
    }

    #[test]
    fn glyph_index_is_byte_minus_32_and_control_bytes_use_the_space() {
        let f = font();
        assert_eq!(f.glyph(' '), f.glyph('\t'));
        assert_eq!(f.glyph('A').unwrap()[0], 3.0 * (65 - 32) as f32);
        // 'é' is byte 0xE9 in code page 1252.
        assert_eq!(f.glyph('é').unwrap()[0], 3.0 * (0xE9 - 32) as f32);
        assert_eq!(f.glyph_width('A'), 3);
        assert_eq!(f.glyph_width('B'), 2);
        assert_eq!(f.advance('B', 1), 3.0);
    }

    fn comp(name: &str, geom: [i32; 4], flags: &[&str]) -> Component {
        let mut c = Component::new("Panel");
        c.name = name.into();
        for (k, v) in ["left", "top", "width", "height"].iter().zip(geom) {
            c.props.set(k, Value::Int(v));
        }
        for f in flags {
            c.props.set(f, Value::Bool(true));
        }
        c
    }

    #[test]
    fn a_title_bar_drags_its_window_inside_the_screen() {
        // As GRAVEYARD: the window has drag_std_process and stays inside its
        // parent; its title bar has can_drag only.
        let mut panel = comp("GRAVEYARD", [181, 93, 300, 200], &["drag_std_process"]);
        panel.props.set("can_be_outside", Value::Bool(false));
        let mut bar = comp("title", [0, 0, 300, 20], &["can_drag"]);
        bar.events.push(("MT_DRAG".into(), "PanelDragAction".into()));
        panel.children.push(bar);
        let mut root = comp("GAME_WINDOW", [0, 0, 1024, 768], &[]);
        root.children.push(panel);
        let mut w = Window { name: "T".into(), path: String::new(), root, report: Default::default(), input: Default::default() };
        w.layout(1024, 768);
        let msgs = |ev: &[UiEvent]| ev.iter().filter_map(|e| match e { UiEvent::Message { message, .. } => Some(message.clone()), _ => None }).collect::<Vec<_>>();
        w.handle(Input::Move { x: 200, y: 100 });
        w.handle(Input::Down { x: 200, y: 100, button: MouseButton::Left });
        let ev = w.handle(Input::Move { x: 210, y: 105 });
        assert_eq!(msgs(&ev), ["MT_BEGINDRAG", "MT_MOUSEEXIT", "MT_DRAG"]);
        // The move that begins the drag keeps its own position (0x7bb810),
        // so the window moves from the next one on.
        assert_eq!(w.root.find("GRAVEYARD").unwrap().props.int("left"), 181);
        w.handle(Input::Move { x: 220, y: 110 });
        let g = w.root.find("GRAVEYARD").unwrap();
        assert_eq!((g.props.int("left"), g.props.int("top")), (191, 98));
        assert_eq!(g.client.x, 191);
        // Past the right edge: kept inside (0x7bd220).
        w.handle(Input::Move { x: 2000, y: 105 });
        assert_eq!(w.root.find("GRAVEYARD").unwrap().props.int("left"), 1024 - 300);
        let ev = w.handle(Input::Up { x: 2000, y: 105, button: MouseButton::Left });
        assert_eq!(msgs(&ev), ["MT_ENDDRAG"]);
        assert!(w.input.drag.is_none());
        // A component without can_drag does not move.
        w.handle(Input::Move { x: 1000, y: 200 });
        w.handle(Input::Down { x: 1000, y: 200, button: MouseButton::Left });
        w.handle(Input::Move { x: 900, y: 200 });
        assert_eq!(w.root.find("GRAVEYARD").unwrap().props.int("top"), 93);
        assert!(w.input.drag.is_none());
    }
}

/// A layout m2online generated (`<!-- m2online: generated ... -->` near the top).
fn is_generated(data: &[u8]) -> bool {
    let head = &data[..data.len().min(256)];
    head.windows(19).any(|w| w == b"<!-- m2online: gene")
}

/// `color` (ARGB) with its alpha multiplied by `a`.
fn scale_alpha(color: u32, a: f32) -> u32 {
    let al = ((color >> 24) as f32 * a).round().clamp(0.0, 255.0) as u32;
    (color & 0x00ff_ffff) | (al << 24)
}

#[cfg(test)]
mod effect_tests {
    use super::*;

    fn gui() -> Gui {
        Gui { skin: Skin::default(), loc: Localization::default(), store: TextureStore::default(), tuvs: HashMap::new(), fonts: HashMap::new(), missing: BTreeSet::new(), clock: 0.0, timed: false }
    }

    fn faded() -> Component {
        let mut c = Component::new("Panel");
        c.props.set("visible", Value::Bool(false));
        c.props.set("effect_enabled", Value::Bool(true));
        c.props.set("effect_time", Value::Int(400));
        c
    }

    /// 0x7bd220 → 0x7bc590: a shown FADE component goes 0 → 1 over
    /// `effect_time`, a hidden one 1 → 0 and is drawn until then.
    #[test]
    fn fades_run_on_the_interface_clock() {
        let mut g = gui();
        let mut c = faded();
        g.advance(0);
        assert_eq!(g.effect_alpha(&c, false), None);
        c.props.set("visible", Value::Bool(true));
        assert_eq!(g.effect_alpha(&c, true), Some(0.0));
        g.advance(100);
        assert_eq!(g.effect_alpha(&c, true), Some(0.25));
        g.advance(300);
        assert_eq!(g.effect_alpha(&c, true), None);
        assert_eq!(g.effect_alpha(&c, false), Some(1.0));
        g.advance(200);
        assert_eq!(g.effect_alpha(&c, false), Some(0.5));
        g.advance(200);
        assert_eq!(g.effect_alpha(&c, false), None);
    }

    /// Without `advance` (tests, `--shot`) effects complete at once.
    #[test]
    fn untimed_effects_complete_at_once() {
        let g = gui();
        let c = faded();
        assert_eq!(g.effect_alpha(&c, false), None);
        assert_eq!(g.effect_alpha(&c, true), None);
        assert_eq!(scale_alpha(0x80ff_0000, 0.5), 0x40ff_0000);
    }
}

#[cfg(test)]
mod focus_tests {
    use super::*;

    fn focusable(name: &str) -> Component {
        let mut c = Component::new("Button");
        c.name = name.into();
        c.props.set("wants_focus", Value::Bool(true));
        c
    }

    /// 0x793e10: Tab walks the `wants_focus` components in tree order,
    /// passing over hidden or inactive ones, and wraps.
    #[test]
    fn tab_moves_the_focus_in_tree_order() {
        let mut root = Component::new("Panel");
        let mut a = focusable("a");
        a.children.push(focusable("a1"));
        let mut b = focusable("b");
        b.props.set("visible", Value::Bool(false));
        let mut c = focusable("c");
        c.props.set("active", Value::Bool(false));
        root.children = vec![a, b, c, focusable("d")];
        let mut w = Window { name: "W".into(), path: String::new(), root, report: BuildReport::default(), input: InputState::default() };
        let mut order = Vec::new();
        for _ in 0..4 {
            assert!(w.focus_next());
            order.push(w.input.focus.clone().unwrap());
        }
        assert_eq!(order, vec![vec![0], vec![0, 0], vec![3], vec![0]]);
    }
}
