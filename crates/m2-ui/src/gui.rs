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

/// A list's prev / next scroll buttons (see [`Gui::list_buttons`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ListButtons {
    pub prev: Rect,
    pub next: Rect,
    /// Whether each is active.
    pub on: [bool; 2],
    /// Normal, down, disabled and highlight texture of each.
    pub textures: [[String; 4]; 2],
}

/// Where a ScrollText's bar and its parts are (see
/// [`Gui::scroll_text_bar`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ScrollBarGeom {
    pub bar: Rect,
    pub dec: Rect,
    pub inc: Rect,
    pub track: Rect,
    pub slider: Rect,
    /// The bar's `size`: the text's height less the box's.
    pub size: i32,
    /// Track pixels per position (+0x1880).
    pub ratio: f32,
    /// `step_size` of the ScrollBar.
    pub step: i32,
    /// dec, inc, back and slider textures.
    pub textures: [String; 4],
    /// dec and inc `highlight_texture`s (`*_button_highlight_texture`,
    /// set on the buttons by 0x7e0430).
    pub highlight: [String; 2],
}

impl ScrollBarGeom {
    /// One step of 0x7e0120 from `pos` toward `dir`: max(step_size,
    /// size × step_size / 100), clamped to 0..size by 0x7dfb20.
    pub fn step_from(&self, pos: i32, dir: i32) -> i32 {
        let step = self.step.max(self.size * self.step / 100);
        (pos + dir * step).clamp(0, self.size)
    }

    /// The position whose slider top is at `y`.
    pub fn pos_at(&self, y: i32) -> i32 {
        if self.ratio <= 0.0 {
            return 0;
        }
        (((y - self.track.y) as f32 / self.ratio) as i32).clamp(0, self.size)
    }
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
    /// A ScrollText whose bar slider is held, and where in the slider it
    /// was taken (pixels from its top) [I].
    pub bar_drag: Option<(Vec<usize>, i32)>,
    /// A ScrollText whose `dec_button` (-1) or `inc_button` (1) the left
    /// button went down on, for the click on release [I].
    pub bar_press: Option<(Vec<usize>, i32)>,
    /// The last mouse position [`Window::handle`] or
    /// [`Gui::scroll_bar_input`] saw, for the highlight of the bar,
    /// counter and slider buttons.
    pub mouse: Option<(i32, i32)>,
    /// The slider or counter, and its part (-1 decrease button, 1
    /// increase button, 0 slider track), the left button went down on;
    /// it acts on the click (see `controls`).
    pub control_press: Option<(String, i32)>,
    /// The mouse x while a slider's truck is dragged (pressed on the track
    /// and moved), for drawing the truck there (0x7e51a0 → 0x7e4e20).
    pub control_drag: Option<i32>,
    /// A list whose `scroll_button_prev` (-1) or `scroll_button_next` (1)
    /// the left button went down on, for the click on release.
    pub list_button_press: Option<(Vec<usize>, i32)>,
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

    /// The path of the first component named `name` (pre-order).
    pub fn path_of(&self, name: &str) -> Option<Vec<usize>> {
        fn walk(c: &Component, name: &str, path: &mut Vec<usize>) -> bool {
            if c.name.eq_ignore_ascii_case(name) {
                return true;
            }
            for (i, ch) in c.children.iter().enumerate() {
                path.push(i);
                if walk(ch, name, path) {
                    return true;
                }
                path.pop();
            }
            false
        }
        let mut path = Vec::new();
        walk(&self.root, name, &mut path).then_some(path)
    }

    pub fn component(&self, path: &[usize]) -> Option<&Component> {
        let mut c = &self.root;
        for &i in path {
            c = c.children.get(i)?;
        }
        Some(c)
    }

    pub fn component_mut(&mut self, path: &[usize]) -> Option<&mut Component> {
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
        self.input.mouse = Some((x, y));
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
    /// alpha while a fade runs. SCROLL_* components are shown or hidden at
    /// once: the shipped ones never change their own `visible`, so the game
    /// never starts them either (ui.md "Effects") [R].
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
            let drag = win.input.control_press.as_ref().filter(|(n, p)| *p == 0 && n.eq_ignore_ascii_case(&c.name)).and(win.input.control_drag);
            self.draw_value_control(vfs, c, &kind, win.input.mouse, drag, clip, list);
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
                let (w, _) = self.scroll_text_bar(vfs, c);
                let pos = c.props.int("current_slider_pos");
                (Rect { y: r.y - pos, h: r.h + pos, w, ..r }, clip.intersect(&Rect { w, ..r }))
            } else {
                (c.client, clip)
            };
            self.draw_text(vfs, &shown, &font, color, tr, &opts, tclip, list);
        }
        if kind == "EDIT" {
            self.draw_edit_marks(vfs, c, &text, &font, clip, list);
        }
        if kind == "SCROLLTEXT" {
            if let (_, Some(g)) = self.scroll_text_bar(vfs, c) {
                self.draw_scroll_bar(vfs, &g, win.input.mouse, clip, list);
            }
        }
        let inner = if c.props.bool("clip") { clip.intersect(&c.client) } else { clip };
        for (i, child) in c.children.iter().enumerate() {
            path.push(i);
            self.draw_component(vfs, win, child, path, inner, list);
            path.pop();
        }
        if kind == "CONTROLSLIST" {
            if let Some(g) = self.list_bar(vfs, c) {
                self.draw_scroll_bar(vfs, &g, win.input.mouse, clip, list);
            }
            if let Some(b) = self.list_buttons(vfs, c) {
                let held = win.input.list_button_press.as_ref().filter(|(p, _)| p == path).map(|(_, d)| *d);
                for (i, r) in [b.prev, b.next].into_iter().enumerate() {
                    let over = win.input.mouse.is_some_and(|(x, y)| r.contains(x, y));
                    let dir = if i == 0 { -1 } else { 1 };
                    // Normal, down, disabled, highlight; an empty one keeps
                    // the normal texture, as for any Button.
                    let [n, down, off, hl] = &b.textures[i];
                    let alt = if !b.on[i] {
                        off
                    } else if held == Some(dir) && over {
                        down
                    } else if over {
                        hl
                    } else {
                        n
                    };
                    let t = if alt.is_empty() { n } else { alt };
                    if !t.is_empty() {
                        self.draw_texture(vfs, t, r, 0xFFFF_FFFF, clip, list);
                    }
                }
            }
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
    /// Lay an edit line out in its box (`edit::EditLine::fit`): the text
    /// as shown, measured in the box's font (loaded fonts only; nothing
    /// happens before the font is drawn once) against the client width.
    pub fn fit_edit(&self, c: &Component, line: &mut crate::edit::EditLine) {
        let key = c.props.str("font").trim().to_ascii_uppercase();
        let Some(Some(f)) = self.fonts.get(&key) else { return };
        let kerning = c.props.int("kerning");
        let width = |s: &str| crate::edit::shown(c, s).chars().map(|ch| f.advance(ch, kerning)).sum::<f32>();
        line.fit(&width, c.client.w as f32);
    }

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
    /// the counter's value text. A button under the mouse shows its
    /// highlight texture: the counter's buttons are Buttons whose
    /// `highlight_texture` is `cn_button_*_texture_highlight` (0x7b4390)
    /// [O]; the slider's is `sb_button_*_highlight_texture` (0x7e3cc0) [O].
    /// A slider or counter. `drag` is the mouse x while the slider's truck
    /// is dragged. The slider hands its buttons `sb_button_*_texture`,
    /// `*_highlight_texture` and `*_disabled_texture` (0x7e6b00); a Button
    /// shows the disabled texture while inactive, and the slider code never
    /// switches its buttons off itself (no use of the ids 0xa0de20 /
    /// 0xa0de2c outside 0x7e3cc0) [O], so [I] they show it while the slider
    /// is inactive.
    fn draw_value_control(&mut self, vfs: &Vfs, c: &Component, kind: &str, mouse: Option<(i32, i32)>, drag: Option<i32>, clip: Rect, list: &mut DrawList) {
        let (dec, inc) = crate::controls::control_buttons(c);
        let pre = if kind == "COUNTER" { "cn" } else { "sb" };
        for (r, k) in [(dec, "dec"), (inc, "inc")] {
            let over = c.active() && mouse.is_some_and(|(x, y)| r.contains(x, y));
            let hl = if kind == "COUNTER" { format!("cn_button_{k}_texture_highlight") } else { format!("sb_button_{k}_highlight_texture") };
            let hl = c.props.str(&hl);
            let off = c.props.str(&format!("sb_button_{k}_disabled_texture"));
            let t = if kind != "COUNTER" && !c.active() && !off.trim().is_empty() {
                off
            } else if over && !hl.trim().is_empty() {
                hl
            } else {
                c.props.str(&format!("{pre}_button_{k}_texture"))
            };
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
            let x = crate::controls::slider_x(t, at, vals.len()) - tw / 2;
            // Dragged, the truck's left edge follows the mouse, kept to
            // hspace − truck/2 ..= width − hspace − truck/2 (0x7e4e20) [O].
            let x = match drag {
                Some(mx) => {
                    let hs = c.props.int("slider_hspace");
                    let (lo, hi) = (hs - tw / 2, c.client.w - hs - tw / 2);
                    c.client.x + if (lo..=hi).contains(&(mx - c.client.x)) { mx - c.client.x } else if mx - c.client.x < lo { lo } else { hi }
                }
                None => x,
            };
            let y = c.client.y + (c.client.h - th) / 2 + c.props.int("truck_vpos");
            self.draw_texture(vfs, truck.trim(), Rect { x, y, w: tw, h: th }, 0xFFFF_FFFF, clip, list);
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

    /// The bar of a `ScrollText` (GUI::ScrollText 0x795680, its ScrollBar
    /// child +0x18b4 aligned `AL_RIGHT AL_CLIENT` by 0x794ba0) [O exe
    /// decompile-all, assembly via REA]. The layout 0x795d10 narrows the
    /// label by the bar's width when `scroll_bar_visible` is set, measures
    /// the text there (0x7c6250) and shows the bar (+0x18bc) when the text
    /// is taller than the box; the label then keeps the narrowed width, and
    /// the bar's `size` is the text's height less the box's. The ScrollBar
    /// (vftable 0x8d0fb0; class defaults `SCROLLBAR` in dpv.xml: width 20,
    /// step_size 5, the M2_SCROLL_V_* textures) puts `dec_button` at the
    /// top and `inc_button` at the bottom at their textures' sizes
    /// (adjust_bounds, 0x7e0430), the back panel between them (top = the
    /// button's height, height = H − 2 × that, the button's width) and the
    /// slider, centred across, at ftol(pos × (track − slider) / size), or
    /// track − slider from `size` on (0x7df3f0). Returns the text's width
    /// and the bar when shown. [I] the slider's offset counts from the
    /// track's top; ftol truncates.
    pub fn scroll_text_bar(&mut self, vfs: &Vfs, c: &Component) -> (i32, Option<ScrollBarGeom>) {
        let r = c.client;
        let d = self.skin.defaults.get("SCROLLBAR").cloned().unwrap_or_default();
        let bw = d.get("width").map_or(20, Value::as_int);
        let flag = c.props.bool_or("scroll_bar_visible", true);
        let narrowed = if flag { r.w - bw } else { r.w };
        self.caption_height(vfs, c);
        let th = self.text_height_in(c, narrowed);
        if !flag || th <= r.h {
            return (r.w, None);
        }
        let tex = |n: &str| d.str(n).trim().to_owned();
        let textures = [tex("dec_button_texture"), tex("inc_button_texture"), tex("back_texture"), tex("slider_texture")];
        let highlight = [tex("dec_button_highlight_texture"), tex("inc_button_highlight_texture")];
        let bar = Rect { x: r.x + r.w - bw, y: r.y, w: bw, h: r.h };
        let step = d.get("step_size").map_or(5, Value::as_int);
        let g = self.bar_geom(vfs, bar, th - r.h, c.props.int("current_slider_pos"), step, textures, highlight);
        (narrowed, Some(g))
    }

    /// A vertical ScrollBar's parts in `bar` (0x7df3f0, see
    /// [`Gui::scroll_text_bar`]).
    #[allow(clippy::too_many_arguments)]
    fn bar_geom(&mut self, vfs: &Vfs, bar: Rect, size: i32, pos: i32, step: i32, textures: [String; 4], highlight: [String; 2]) -> ScrollBarGeom {
        let (btw, bth) = self.unit_size(vfs, &textures[1]).unwrap_or((bar.w, bar.w));
        let (sw, sh) = self.unit_size(vfs, &textures[3]).unwrap_or((bar.w, bar.w));
        let track = Rect { x: bar.x, y: bar.y + bth, w: btw, h: bar.h - 2 * bth };
        let ratio = if size > 0 { (track.h - sh) as f32 / size as f32 } else { 0.0 };
        let off = if pos >= size { track.h - sh } else { (ratio * pos as f32) as i32 };
        ScrollBarGeom {
            bar,
            dec: Rect { x: bar.x, y: bar.y, w: btw, h: bth },
            inc: Rect { x: bar.x, y: bar.y + bar.h - bth, w: btw, h: bth },
            track,
            slider: Rect { x: bar.x + (btw - sw) / 2, y: track.y + off, w: sw, h: sh },
            size,
            ratio,
            step,
            textures,
            highlight,
        }
    }

    /// The ScrollBar of a `SYSTEM_SCROLL` ControlsList (orientation
    /// strategy vftable 0x8cd6dc) [O exe decompile-all; vftables via REA
    /// read_bytes]. 0x7a70c0 makes the child `scroll_bar` with the list's
    /// `sb_button_inc/dec_texture`, their `_highlight_texture`s,
    /// `sb_scroll_line_texture` (back) and `sb_slider_texture`; 0x7a4e20
    /// puts it at top 0, left = the list's `width` + `buttons_border`, as
    /// high as the list (its width the SCROLLBAR default, 20); 0x7a45c0
    /// sets `size` = items − `size_columns` × `size_rows`, `step_size` and
    /// `wheel_size` = `scroll_speed`, `page_size` = `size_rows`. 0x7a25a0
    /// shows it when `show_scroll_buttons` is set and the lines are more
    /// than `size_rows` (0x79ea00), else hides it. Moving it shows the
    /// rows from that line on (0x7a9320, [`Window::place_list`]).
    pub fn list_bar(&mut self, vfs: &Vfs, c: &Component) -> Option<ScrollBarGeom> {
        if !c.kind.eq_ignore_ascii_case("ControlsList") || !crate::list::has_bar(c) {
            return None;
        }
        let n = c.props.int("runtime_items_count").max(0);
        let cols = c.props.int("size_columns").max(1);
        let rows = c.props.int("size_rows").max(1);
        if (n + cols - 1) / cols <= rows {
            return None;
        }
        let d = self.skin.defaults.get("SCROLLBAR").cloned().unwrap_or_default();
        let bw = d.get("width").map_or(20, Value::as_int);
        let tex = |n: &str| c.props.str(n).trim().to_owned();
        let textures = [tex("sb_button_dec_texture"), tex("sb_button_inc_texture"), tex("sb_scroll_line_texture"), tex("sb_slider_texture")];
        let highlight = [tex("sb_button_dec_highlight_texture"), tex("sb_button_inc_highlight_texture")];
        let r = c.client;
        let bar = Rect { x: r.x + c.props.int("width") + c.props.int("buttons_border"), y: r.y, w: bw, h: r.h };
        let size = (n - cols * rows).max(0);
        Some(self.bar_geom(vfs, bar, size, c.props.int("current_slider_pos"), c.props.int("scroll_speed"), textures, highlight))
    }

    /// The `scroll_button_prev` / `scroll_button_next` Buttons of a VERTICAL
    /// or HORIZONTAL list (0x79f0d0): their `texture`, `down_texture`,
    /// `disabled_texture` and `highlight_texture` are the list's
    /// `button_prev_texture` … (0x780050 links them), they may stand
    /// outside the list, and they click ActionScrollToPrevItem /
    /// ActionScrollToNextItem (event 0xb). 0x7a25a0 shows them when
    /// `show_scroll_buttons` is set and the lines are more than those shown
    /// (`size_rows` < the longest column; for HORIZONTAL `size_columns` <
    /// the columns), and then has the iterator switch them (0x79ec50: back
    /// on while the view is past the first line, on while lines are left
    /// after the view; the cyclic 0x79efd0: both on). 0x7a3fb0 (VERTICAL)
    /// centres them across the list, `prev` at top `buttons_border` − its
    /// height and `next` at the list's height − `buttons_border`; 0x7a5150
    /// (HORIZONTAL) does the same sideways [O]. The list's size is that of
    /// its shown items (0x7a27a0). The wheel's ActionMouseScrollItems
    /// (event 0x13) names no action class: the string is used only in
    /// 0x79f0d0, and only Prev/Next are registered (0x7a9b80, 0x7a9be0), so
    /// the wheel on the buttons does nothing [O; I an unknown action is
    /// ignored]. [I] each Button is its texture's size (Button
    /// `adjust_bounds`), else the BUTTON default 48 × 48.
    pub fn list_buttons(&mut self, vfs: &Vfs, c: &Component) -> Option<ListButtons> {
        if !c.kind.eq_ignore_ascii_case("ControlsList") || !c.props.bool("show_scroll_buttons") {
            return None;
        }
        let o = c.props.str("panel_orientation");
        if o.eq_ignore_ascii_case("SYSTEM_SCROLL") {
            return None;
        }
        let geo = crate::list::ListGeometry::decode(&c.props.str("list_geometry"))?;
        let n = c.props.int("runtime_items_count").max(0) as usize;
        if n.div_ceil(geo.unit()) <= geo.lines_shown() {
            return None;
        }
        let line = crate::list::first_shown(n, &geo, c.props.int("current_slider_pos")) / geo.unit();
        let on = if geo.cyclic { [true, true] } else { [line > 0, (line as i32) < crate::list::last_pos(n, &geo)] };
        let tex = |k: &str| {
            ["", "_down", "_disabled", "_highlight"].map(|s| c.props.str(&format!("button_{k}{s}_texture")).trim().to_owned())
        };
        let textures = [tex("prev"), tex("next")];
        let d = self.skin.defaults.get("BUTTON").cloned().unwrap_or_default();
        let dw = d.get("width").map_or(48, Value::as_int);
        let dh = d.get("height").map_or(48, Value::as_int);
        let mut size = |t: &str| if t.is_empty() { None } else { self.unit_size(vfs, t) };
        let (pw, ph) = size(&textures[0][0]).unwrap_or((dw, dh));
        let (nw, nh) = size(&textures[1][0]).unwrap_or((dw, dh));
        let b = c.props.int("buttons_border");
        let border = c.props.int("item_border");
        let (w, h) = (geo.cols as i32 * geo.px - border, geo.rows as i32 * geo.py - border);
        let (x, y) = (c.client.x, c.client.y);
        let (prev, next) = if geo.col_major {
            (Rect { x: x + b - pw, y: y + (h - ph) / 2, w: pw, h: ph }, Rect { x: x + w - b, y: y + (h - nh) / 2, w: nw, h: nh })
        } else {
            (Rect { x: x + (w - pw) / 2, y: y + b - ph, w: pw, h: ph }, Rect { x: x + (w - nw) / 2, y: y + h - b, w: nw, h: nh })
        };
        Some(ListButtons { prev, next, on, textures })
    }

    /// The bar of a ScrollText or a ControlsList.
    fn bar_of(&mut self, vfs: &Vfs, c: &Component) -> Option<ScrollBarGeom> {
        if c.kind.eq_ignore_ascii_case("ScrollText") {
            self.scroll_text_bar(vfs, c).1
        } else {
            self.list_bar(vfs, c)
        }
    }

    /// The ScrollText or list whose bar is under (x, y).
    fn bar_at(&mut self, vfs: &Vfs, win: &Window, x: i32, y: i32) -> Option<Vec<usize>> {
        // A ScrollText's bar is inside it; a list's is beside it.
        fn find(c: &Component, x: i32, y: i32, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
            if !c.visible() {
                return;
            }
            let text = c.kind.eq_ignore_ascii_case("ScrollText") && c.client.contains(x, y);
            if text || (c.kind.eq_ignore_ascii_case("ControlsList") && crate::list::has_bar(c)) {
                out.push(path.clone());
            }
            for (i, ch) in c.children.iter().enumerate() {
                path.push(i);
                find(ch, x, y, path, out);
                path.pop();
            }
        }
        let mut all = Vec::new();
        find(&win.root, x, y, &mut Vec::new(), &mut all);
        all.into_iter().rev().find(|p| win.component(p).and_then(|c| self.bar_of(vfs, c)).is_some_and(|g| g.bar.contains(x, y)))
    }

    /// 0x795ae0: when a ScrollText's text is taller than its box, put its
    /// bar at the end (`size`, through 0x7dfb20 and 0x7c6000). The chats
    /// call it after adding a line (0x46a6a0 lobby, 0x5c13f0 in game) [O].
    /// Run it after a layout. Returns whether the position changed.
    pub fn scroll_text_to_end(&mut self, vfs: &Vfs, win: &mut Window, name: &str) -> bool {
        let Some(path) = win.path_of(name) else { return false };
        let Some(c) = win.component(&path) else { return false };
        if !c.kind.eq_ignore_ascii_case("ScrollText") {
            return false;
        }
        match self.scroll_text_bar(vfs, c) {
            (_, Some(g)) => self.set_slider(win, &path, g.size),
            _ => false,
        }
    }

    /// The bar's parts; a button under the mouse shows its
    /// `highlight_texture` (the Button look, as [`Window::button_state`]).
    fn draw_scroll_bar(&mut self, vfs: &Vfs, g: &ScrollBarGeom, mouse: Option<(i32, i32)>, clip: Rect, list: &mut DrawList) {
        let [dec, inc, back, slider] = &g.textures;
        let over = |r: Rect, i: usize| !g.highlight[i].is_empty() && mouse.is_some_and(|(x, y)| r.contains(x, y));
        let dec = if over(g.dec, 0) { &g.highlight[0] } else { dec };
        let inc = if over(g.inc, 1) { &g.highlight[1] } else { inc };
        for (t, r) in [(back, g.track), (dec, g.dec), (inc, g.inc), (slider, g.slider)] {
            if !t.is_empty() {
                self.draw_texture(vfs, t, r, 0xFFFF_FFFF, clip, list);
            }
        }
    }

    /// The mouse wheel over a `ScrollText`: the wheel reaches its bar
    /// (secondary vftable 0x8d0f6c +0x20 = 0x7e0330), which aims its target
    /// (+0x1888) 5 × `wheel_size` past the position (+0x1878), down for a
    /// backward notch. The next layout (vt+0x3c = 0x7e0120) moves the
    /// position one step of max(step_size, size × step_size / 100) toward
    /// the target, and 0x7dfb20, which clamps it to 0..size, sets the
    /// target to it too, so a notch moves the text one step [O assembly].
    /// The label's offset (+0x1860, `current_slider_pos`) follows the bar
    /// (0x795750 → 0x7c6000). Returns whether a ScrollText under (x, y)
    /// moved. [I] each notch is its own step.
    pub fn wheel_scroll_text(&mut self, vfs: &Vfs, win: &mut Window, x: i32, y: i32, notches: i32) -> bool {
        match self.scroll_text_at(win, x, y) {
            Some(path) => self.scroll_text_by(vfs, win, &path, notches),
            None => false,
        }
    }

    fn scroll_text_at(&self, win: &Window, x: i32, y: i32) -> Option<Vec<usize>> {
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
        best
    }

    /// [`Gui::wheel_scroll_text`] for the hovered component: the nearest
    /// `ScrollText`, or `ControlsList` showing a scroll bar, at or above
    /// it. A list's bar has `wheel_size` = `scroll_speed` (0x7a45c0) [O];
    /// [I] the wheel over its rows reaches the bar as over a ScrollText.
    /// Returns whether it moved.
    pub fn wheel_scroll_hovered(&mut self, vfs: &Vfs, win: &mut Window, notches: i32) -> bool {
        let Some(mut path) = win.input.hover.clone() else { return false };
        loop {
            let takes = win.component(&path).is_some_and(|c| {
                c.kind.eq_ignore_ascii_case("ScrollText") || (c.kind.eq_ignore_ascii_case("ControlsList") && crate::list::has_bar(c))
            });
            if takes {
                return self.scroll_text_by(vfs, win, &path, notches);
            }
            if path.pop().is_none() {
                return false;
            }
        }
    }

    fn scroll_text_by(&mut self, vfs: &Vfs, win: &mut Window, path: &[usize], notches: i32) -> bool {
        let Some(c) = win.component(path) else { return false };
        let wheel = if c.kind.eq_ignore_ascii_case("ControlsList") { c.props.int("scroll_speed") } else { c.props.get("wheel_size").map_or(25, Value::as_int) };
        let Some(g) = self.bar_of(vfs, c) else { return false };
        let old = c.props.int("current_slider_pos");
        let mut pos = old;
        for _ in 0..notches.unsigned_abs() {
            // target − position = 5 × wheel × (forward ? −1 : +1)
            let dir = (wheel * 5).signum() * if notches > 0 { -1 } else { 1 };
            pos = g.step_from(pos, dir);
        }
        self.set_slider(win, path, pos)
    }

    fn set_slider(&mut self, win: &mut Window, path: &[usize], pos: i32) -> bool {
        let Some(c) = win.component_mut(path) else { return false };
        let old = c.props.int("current_slider_pos");
        c.props.set("current_slider_pos", Value::Int(pos));
        if c.kind.eq_ignore_ascii_case("ControlsList") && pos != old {
            let name = c.name.clone();
            win.place_list(&name);
            let (w, h) = win.input.size;
            win.layout(w, h);
        }
        pos != old
    }

    /// The mouse on a ScrollText's bar; true when the bar took the event.
    /// The bar's ScrollSubscribers (vftable 0x8d1054, made by 0x7e0430 for
    /// inc 0, dec 1, back 2, slider 3) take the press (slot 3, 0x7e15f0 →
    /// 0x7dfd80), the release (slot 4, 0x7e1610: target = position) and
    /// the click (slot 5, 0x7e1630 → 0x7dff10) [O]. A press on
    /// `inc_button` / `dec_button` aims the target at `size` / 0, so the
    /// next layout (0x7e0120) takes one step that way, then 0x7dfb20 sets
    /// the target to the position: holding a button does not repeat, and
    /// SCROLLBAR and Button have no repeat property [O]. The click then
    /// moves the position by size × step_size / 100 (0x7dff10: 0 = on,
    /// 1 = back) [O]; [I] slot 3 is the press and slot 5 the click (the
    /// Edit's slot 3, 0x7cc230, takes the focus), and the click needs the
    /// release on the same button. A press on the back panel aims the
    /// target at the pressed point and the next layout takes one step there (0x7dfd80 kind 2, then
    /// 0x7e0120); the slider follows the mouse while held, at once
    /// (0x7e00b0 kind 3 sets position and target). [I] the pressed
    /// point is converted with the track's ratio, keeping where the
    /// slider was taken.
    pub fn scroll_bar_input(&mut self, vfs: &Vfs, win: &mut Window, input: Input) -> bool {
        let (Input::Move { x, y } | Input::Down { x, y, .. } | Input::Up { x, y, .. }) = input;
        win.input.mouse = Some((x, y));
        if self.list_button_input(vfs, win, input) {
            return true;
        }
        if let Input::Up { button: MouseButton::Left, .. } = input {
            if let Some((path, dir)) = win.input.bar_press.take() {
                let Some(c) = win.component(&path) else { return true };
                let Some(g) = self.bar_of(vfs, c) else { return true };
                let on = if dir < 0 { g.dec } else { g.inc };
                if on.contains(x, y) {
                    let pos = c.props.int("current_slider_pos");
                    self.set_slider(win, &path, (pos + dir * (g.size * g.step / 100)).clamp(0, g.size));
                }
                return true;
            }
        }
        match input {
            Input::Down { x, y, button: MouseButton::Left } => {
                let Some(path) = self.bar_at(vfs, win, x, y) else { return false };
                let Some(c) = win.component(&path) else { return false };
                let Some(g) = self.bar_of(vfs, c) else { return false };
                if !g.bar.contains(x, y) {
                    return false;
                }
                let pos = c.props.int("current_slider_pos");
                if g.dec.contains(x, y) || g.inc.contains(x, y) {
                    let dir = if g.dec.contains(x, y) { -1 } else { 1 };
                    self.set_slider(win, &path, g.step_from(pos, dir));
                    win.input.bar_press = Some((path, dir));
                } else if g.slider.contains(x, y) {
                    win.input.bar_drag = Some((path, y - g.slider.y));
                } else if g.track.contains(x, y) {
                    let target = g.pos_at(y - g.slider.h / 2);
                    let dir = (target - pos).signum();
                    if dir != 0 {
                        self.set_slider(win, &path, g.step_from(pos, dir));
                    }
                }
                true
            }
            Input::Move { y, .. } => {
                let Some((path, grab)) = win.input.bar_drag.clone() else { return false };
                let Some(c) = win.component(&path) else { return false };
                let Some(g) = self.bar_of(vfs, c) else { return false };
                self.set_slider(win, &path, g.pos_at(y - grab));
                true
            }
            Input::Up { button: MouseButton::Left, .. } => win.input.bar_drag.take().is_some(),
            _ => false,
        }
    }

    /// A list's prev / next button: a left press on an active one, then the
    /// release on it, steps the list a line ([`Window::list_step`]).
    fn list_button_input(&mut self, vfs: &Vfs, win: &mut Window, input: Input) -> bool {
        match input {
            Input::Down { x, y, button: MouseButton::Left } => {
                fn find(c: &Component, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
                    if !c.visible() {
                        return;
                    }
                    if c.kind.eq_ignore_ascii_case("ControlsList") && c.props.bool("show_scroll_buttons") {
                        out.push(path.clone());
                    }
                    for (i, ch) in c.children.iter().enumerate() {
                        path.push(i);
                        find(ch, path, out);
                        path.pop();
                    }
                }
                let mut all = Vec::new();
                find(&win.root, &mut Vec::new(), &mut all);
                for path in all.into_iter().rev() {
                    let Some(b) = win.component(&path).and_then(|c| self.list_buttons(vfs, c)) else { continue };
                    for (i, r) in [b.prev, b.next].into_iter().enumerate() {
                        if r.contains(x, y) {
                            if b.on[i] {
                                win.input.list_button_press = Some((path, if i == 0 { -1 } else { 1 }));
                            }
                            return true;
                        }
                    }
                }
                false
            }
            Input::Up { x, y, button: MouseButton::Left } => {
                let Some((path, dir)) = win.input.list_button_press.take() else { return false };
                let Some(c) = win.component(&path) else { return true };
                let name = c.name.clone();
                let Some(b) = self.list_buttons(vfs, c) else { return true };
                let r = if dir < 0 { b.prev } else { b.next };
                if r.contains(x, y) && win.list_step(&name, dir > 0) {
                    let (w, h) = win.input.size;
                    win.layout(w, h);
                }
                true
            }
            _ => false,
        }
    }

    /// [`Gui::caption_height`] with the fonts loaded so far only (a font
    /// not drawn yet counts as missing).
    pub fn text_height(&self, c: &Component) -> i32 {
        self.text_height_in(c, c.client.w)
    }

    /// [`Gui::text_height`] laid out in `width` pixels.
    pub fn text_height_in(&self, c: &Component, width: i32) -> i32 {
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
        let lines = text::layout(&runs, &fonts, &o, width as f32);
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

#[cfg(test)]
mod scroll_bar_tests {
    use super::*;

    fn geom(size: i32) -> ScrollBarGeom {
        let track = Rect { x: 0, y: 20, w: 20, h: 100 };
        ScrollBarGeom {
            bar: Rect { x: 0, y: 0, w: 20, h: 140 },
            dec: Rect { x: 0, y: 0, w: 20, h: 20 },
            inc: Rect { x: 0, y: 120, w: 20, h: 20 },
            track,
            slider: Rect { x: 0, y: 20, w: 20, h: 20 },
            size,
            ratio: (track.h - 20) as f32 / size as f32,
            step: 5,
            textures: Default::default(),
            highlight: Default::default(),
        }
    }

    /// 0x7e0120: one step of max(step_size, size × step_size / 100),
    /// clamped to 0..size by 0x7dfb20.
    #[test]
    fn a_step_is_the_larger_of_step_size_and_a_share_of_size() {
        assert_eq!(geom(40).step_from(0, 1), 5);
        assert_eq!(geom(400).step_from(0, 1), 20);
        assert_eq!(geom(400).step_from(390, 1), 400);
        assert_eq!(geom(400).step_from(10, -1), 0);
        assert_eq!(geom(400).step_from(10, 0), 10);
    }

    /// The slider's top maps back through the track's ratio (+0x1880).
    #[test]
    fn the_slider_position_maps_through_the_track() {
        let g = geom(160);
        assert_eq!(g.pos_at(20), 0);
        assert_eq!(g.pos_at(60), 80);
        assert_eq!(g.pos_at(500), 160);
        assert_eq!(g.pos_at(-5), 0);
    }
}
