//! Components built from layout XML, and the layout pass.
//!
//! A component element looks like
//! `<Panel><s_name/><s_alias/><i_tabOrder/><difference_list>...</difference_list>
//! <events/><link_table/><components>...</components><regions/></Panel>`
//! (loader at 0x7815b0). Property elements carry their type in the prefix:
//! `s_` string, `i_` integer, `b_` boolean, `f_` float.
//!
//! Property values come, lowest first, from the component type's entry in
//! `DefaultPropertyValues.xml`, from the template when the element is a
//! template instance (`b_is_template_instance` with `s_template_name`,
//! cloned at 0x7815b0 before the difference list is read), and from the
//! element's own `difference_list`. The skin can also force the
//! properties named in `DefaultPropertyList.xml` back to their defaults
//! (0x7bc1b0), but only when its flag at +0x41 is set; the constructor
//! (0x78d6b0) clears it and its only setter (0x78a820) is never called, so
//! the game does not do this and neither do we.

use std::collections::BTreeMap;

use crate::skin::Skin;
use crate::xml::Element;

/// A typed property value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Int(i32),
    Bool(bool),
    Float(f32),
}

impl Value {
    pub fn as_int(&self) -> i32 {
        match self {
            Value::Int(v) => *v,
            Value::Float(v) => *v as i32,
            Value::Bool(v) => *v as i32,
            Value::Str(s) => s.trim().parse().unwrap_or(0),
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            Value::Bool(v) => *v,
            Value::Int(v) => *v != 0,
            Value::Float(v) => *v != 0.0,
            Value::Str(s) => s.trim().eq_ignore_ascii_case("true") || s.trim() == "1",
        }
    }

    pub fn as_str(&self) -> std::borrow::Cow<'_, str> {
        match self {
            Value::Str(s) => s.as_str().into(),
            Value::Int(v) => v.to_string().into(),
            Value::Bool(v) => v.to_string().into(),
            Value::Float(v) => v.to_string().into(),
        }
    }
}

/// Property map keyed by the lower-case name without its type prefix
/// (`i_left` is `left`, `b__use_default_properties` is
/// `_use_default_properties`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Props(pub BTreeMap<String, Value>);

/// Split `i_left` into its type letter and name.
pub fn split_prop(tag: &str) -> Option<(char, String)> {
    let (kind, name) = tag.split_once('_')?;
    let k = match kind.to_ascii_lowercase().as_str() {
        "s" => 's',
        "i" => 'i',
        "b" => 'b',
        "f" => 'f',
        _ => return None,
    };
    Some((k, name.to_ascii_lowercase()))
}

impl Props {
    /// Read every typed child (`<i_left>0</i_left>`) of an element.
    pub fn from_element(e: &Element) -> Props {
        let mut p = Props::default();
        p.apply(e);
        p
    }

    /// Overlay the typed children of an element.
    pub fn apply(&mut self, e: &Element) {
        for c in &e.children {
            let Some((kind, name)) = split_prop(&c.name) else { continue };
            let t = c.text.trim();
            let v = match kind {
                'i' => Value::Int(t.parse::<i64>().map(|v| v as i32).or_else(|_| t.parse::<f64>().map(|v| v as i32)).unwrap_or(0)),
                'b' => Value::Bool(t.eq_ignore_ascii_case("true") || t == "1"),
                'f' => Value::Float(t.parse().unwrap_or(0.0)),
                _ => Value::Str(t.to_owned()),
            };
            self.0.insert(name, v);
        }
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }

    pub fn set(&mut self, name: &str, v: Value) {
        self.0.insert(name.to_owned(), v);
    }

    pub fn int(&self, name: &str) -> i32 {
        self.get(name).map_or(0, Value::as_int)
    }

    pub fn bool(&self, name: &str) -> bool {
        self.get(name).is_some_and(Value::as_bool)
    }

    pub fn bool_or(&self, name: &str, d: bool) -> bool {
        self.get(name).map_or(d, Value::as_bool)
    }

    pub fn str(&self, name: &str) -> String {
        self.get(name).map(|v| v.as_str().into_owned()).unwrap_or_default()
    }

    pub fn float(&self, name: &str) -> f32 {
        match self.get(name) {
            Some(Value::Float(v)) => *v,
            Some(v) => v.as_int() as f32,
            None => 0.0,
        }
    }
}

/// Alignment flags (`AL_*`, values from the name table at 0x7ba570).
pub mod align {
    pub const NONE: u32 = 0;
    pub const CLIENT: u32 = 0x1;
    pub const VCLIENT: u32 = 0xa;
    pub const CENTER: u32 = 0x10;
    pub const HCLIENT: u32 = 0xa0;
    pub const TOP: u32 = 0x100;
    pub const BOTTOM: u32 = 0x1000;
    pub const LEFT: u32 = 0x1_0000;
    pub const RIGHT: u32 = 0x10_0000;
    pub const VCENTER: u32 = 0x100_0000;
    pub const HCENTER: u32 = 0x1000_0000;

    /// Parse an `s_align` value the way 0x7bbe50 does: each flag is set when
    /// its marker occurs anywhere in the text (`_CL`, `_CE`, `_TO`, `_BO`,
    /// `_LE`, `_RI`, `_VCE`, `_HCE`, `_VCL`, `_HCL`), case-sensitively. So
    /// `AL_RIGHTAL_BOTTOM` is right and bottom, `CL_CLIENT` and `AL_CLINET`
    /// are client, and `AL_HLEFT` / `AL_HRIGHT` match nothing.
    pub fn parse(s: &str) -> u32 {
        let marks: [(&str, u32); 10] = [
            ("_CL", CLIENT),
            ("_CE", CENTER),
            ("_TO", TOP),
            ("_BO", BOTTOM),
            ("_LE", LEFT),
            ("_RI", RIGHT),
            ("_VCE", VCENTER),
            ("_HCE", HCENTER),
            ("_VCL", VCLIENT),
            ("_HCL", HCLIENT),
        ];
        marks.iter().filter(|(m, _)| s.contains(m)).fold(0, |a, (_, f)| a | f)
    }
}

/// A rectangle in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    pub fn intersect(&self, o: &Rect) -> Rect {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        Rect { x: x0, y: y0, w: (x1 - x0).max(0), h: (y1 - y0).max(0) }
    }
}

/// `link_table` entry: setting `alias` on the window sets `property` of the
/// child named `child`.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub alias: String,
    pub child: String,
    pub property: String,
}

/// One interface component.
#[derive(Debug, Clone)]
pub struct Component {
    /// Element name: `Panel`, `ButtonWithText`, `Label`...
    pub kind: String,
    pub name: String,
    pub alias: String,
    pub tab_order: i32,
    pub template: Option<String>,
    pub props: Props,
    /// `(message, action)`: `("MT_MOUSELCLICK", "OpenCampaignMenuAction")`.
    pub events: Vec<(String, String)>,
    pub links: Vec<Link>,
    pub children: Vec<Component>,
    /// Absolute client rectangle after layout (hit area, text area).
    pub client: Rect,
    /// Absolute rectangle the background texture covers: the client
    /// rectangle grown by the four `*_border` values.
    pub frame: Rect,
    /// Rectangles the editor saved under `<regions>` (`RectRegion`
    /// `ip2_coord` / `ip2_size`): absolute client rectangles at the size the
    /// layout was saved at. Used to check the layout pass.
    pub regions: Vec<Rect>,
    /// The last layout moved this component back inside its parent
    /// (`can_be_outside` false). The editor saved regions without that
    /// step, so they differ under such a component.
    pub clamped: bool,
    /// Original left/top/width/height kept while an alignment overrides
    /// them, put back when the alignment becomes `AL_NONE` (0x7be280).
    saved: [Option<i32>; 4],
    /// Show/hide effect state, kept by the draw (`Gui::draw`).
    pub fx: std::cell::Cell<Fx>,
}

/// A component's show/hide effect (StartEffect 0x7bc590, started by the
/// property refresh 0x7bd220 when `visible` changes on a component with
/// `effect_enabled`): the visibility last drawn and the running fade.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fx {
    /// `visible` at the last draw (None before the first).
    pub seen: Option<bool>,
    /// A fade runs: from `start` (Gui clock, ms) for `len` ms, in when
    /// `showing`, out otherwise.
    pub active: bool,
    pub showing: bool,
    pub start: f64,
    pub len: f64,
}

/// Problems met while building components.
#[derive(Debug, Clone, Default)]
pub struct BuildReport {
    pub missing_templates: Vec<String>,
    pub components: usize,
}

const GEOM: [&str; 4] = ["left", "top", "width", "height"];

impl Component {
    pub fn new(kind: &str) -> Component {
        Component {
            kind: kind.to_owned(),
            name: String::new(),
            alias: String::new(),
            tab_order: -1,
            template: None,
            props: Props::default(),
            events: Vec::new(),
            links: Vec::new(),
            children: Vec::new(),
            client: Rect::default(),
            frame: Rect::default(),
            regions: Vec::new(),
            clamped: false,
            saved: [None; 4],
            fx: std::cell::Cell::new(Fx::default()),
        }
    }

    /// Build a component tree from its element.
    pub fn build(e: &Element, skin: &Skin, report: &mut BuildReport) -> Component {
        Self::build_depth(e, skin, report, 0)
    }

    fn build_depth(e: &Element, skin: &Skin, report: &mut BuildReport, depth: usize) -> Component {
        report.components += 1;
        let diff = e.child("difference_list");
        // Both marks sit in the difference list or, in some layouts
        // (MULT_FRACTION_NEW), on the element itself.
        let mark = |n: &str| diff.and_then(|d| d.text_of(n)).or_else(|| e.text_of(n));
        let is_instance = mark("b_is_template_instance").is_some_and(|v| v.eq_ignore_ascii_case("true"));
        let tname = mark("s_template_name").filter(|t| !t.is_empty()).map(str::to_owned);
        let mut c = match (&tname, is_instance) {
            (Some(t), true) if depth < 32 => match skin.templates.get(&t.to_ascii_uppercase()) {
                Some(te) => Self::build_depth(te, skin, report, depth + 1),
                None => {
                    report.missing_templates.push(t.clone());
                    Component::with_defaults(&e.name, skin)
                }
            },
            _ => Component::with_defaults(&e.name, skin),
        };
        c.kind = e.name.clone();
        c.template = tname;
        if let Some(n) = e.text_of("s_name") {
            c.name = n.to_owned();
        }
        if let Some(a) = e.text_of("s_alias") {
            c.alias = a.to_owned();
        }
        if let Some(t) = e.text_of("i_tabOrder").and_then(|t| t.parse().ok()) {
            c.tab_order = t;
        }
        if let Some(d) = diff {
            c.props.apply(d);
        }
        if let Some(ev) = e.child("events") {
            for m in &ev.children {
                let msg = m.name.strip_prefix("s_").unwrap_or(&m.name).to_owned();
                c.events.retain(|(k, _)| *k != msg);
                c.events.push((msg, m.text.trim().to_owned()));
            }
        }
        if let Some(lt) = e.child("link_table") {
            for l in &lt.children {
                c.links.push(Link { alias: l.name.clone(), child: l.text_of("s_child_name").unwrap_or("").into(), property: l.text_of("s_child_property_name").unwrap_or("").into() });
            }
        }
        if let Some(rs) = e.child("regions") {
            let xy = |e: Option<&Element>| e.map_or((0, 0), |e| (e.attr("x").and_then(|v| v.trim().parse().ok()).unwrap_or(0), e.attr("y").and_then(|v| v.trim().parse().ok()).unwrap_or(0)));
            c.regions = rs
                .children_named("RectRegion")
                .map(|r| {
                    let (x, y) = xy(r.child("ip2_coord"));
                    let (w, h) = xy(r.child("ip2_size"));
                    Rect { x, y, w, h }
                })
                .collect();
        }
        if let Some(cs) = e.child("components") {
            for ce in &cs.children {
                let child = Self::build_depth(ce, skin, report, depth + 1);
                match c.children.iter_mut().find(|x| !child.name.is_empty() && x.name.eq_ignore_ascii_case(&child.name)) {
                    Some(slot) => *slot = child,
                    None => c.children.push(child),
                }
            }
        }
        c
    }

    fn with_defaults(kind: &str, skin: &Skin) -> Component {
        let mut c = Component::new(kind);
        if let Some(d) = skin.defaults.get(&kind.to_ascii_uppercase()) {
            c.props = d.clone();
        }
        c
    }

    pub fn visible(&self) -> bool {
        self.props.bool_or("visible", true)
    }

    pub fn active(&self) -> bool {
        self.props.bool_or("active", true)
    }

    /// Depth-first search by name (case-insensitive).
    pub fn find(&self, name: &str) -> Option<&Component> {
        if self.name.eq_ignore_ascii_case(name) {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(name))
    }

    pub fn find_mut(&mut self, name: &str) -> Option<&mut Component> {
        if self.name.eq_ignore_ascii_case(name) {
            return Some(self);
        }
        self.children.iter_mut().find_map(|c| c.find_mut(name))
    }

    /// Follow the window's link table: set `alias` to `value` on the linked
    /// child property. Returns false when there is no such link or child.
    pub fn set_linked(&mut self, alias: &str, value: Value) -> bool {
        let Some(l) = self.links.iter().find(|l| l.alias.eq_ignore_ascii_case(alias)).cloned() else { return false };
        match self.find_mut(&l.child) {
            Some(c) => {
                c.props.set(&l.property.to_ascii_lowercase(), value);
                true
            }
            None => false,
        }
    }

    /// Set a window variable the way the game's panels do (they set named
    /// properties on their window, FUN_0045f710 / 0x40a210 / 0x40a030 in
    /// docs/hud.md): the first link table, this component's or a
    /// descendant's (depth first), that names `alias` gets it. False when no
    /// link table names it.
    pub fn set_var(&mut self, alias: &str, value: Value) -> bool {
        if self.set_linked(alias, value.clone()) {
            return true;
        }
        self.children.iter_mut().any(|c| c.set_var(alias, value.clone()))
    }

    /// Number of components in this subtree.
    pub fn count(&self) -> usize {
        1 + self.children.iter().map(Component::count).sum::<usize>()
    }

    fn set_geom(&mut self, i: usize, v: i32) {
        self.props.set(GEOM[i], Value::Int(v));
    }

    fn geom(&self, i: usize) -> i32 {
        self.props.int(GEOM[i])
    }

    /// Apply `s_align` against the parent's size (0x7be280). Integer
    /// arithmetic as in the game, own width and height read before any of
    /// them change.
    pub fn apply_align(&mut self, pw: i32, ph: i32) {
        use align::*;
        let f = align::parse(&self.props.str("align"));
        if f == NONE {
            for i in 0..4 {
                if let Some(v) = self.saved[i].take() {
                    self.set_geom(i, v);
                }
            }
            return;
        }
        for i in 0..4 {
            if self.saved[i].is_none() {
                self.saved[i] = Some(self.geom(i));
            }
        }
        let (w, h) = (self.props.int("width"), self.props.int("height"));
        let (right, bottom) = (self.props.int("right"), self.props.int("bottom"));
        let has = |m: u32| f & m != 0;
        if has(CLIENT) {
            if !has(LEFT) && !has(RIGHT | TOP | BOTTOM) {
                self.set_geom(0, 0);
                self.set_geom(1, 0);
                self.set_geom(2, pw);
                self.set_geom(3, ph);
                return;
            }
            if has(LEFT) {
                self.set_geom(1, 0);
                self.set_geom(3, ph);
            }
            if has(RIGHT) {
                self.set_geom(0, pw - right - w);
                self.set_geom(1, 0);
                self.set_geom(3, ph);
            }
            if has(TOP) {
                self.set_geom(0, 0);
                self.set_geom(2, pw);
            }
            if has(BOTTOM) {
                self.set_geom(1, ph - bottom - h);
                self.set_geom(0, 0);
                self.set_geom(2, pw);
            }
            return;
        }
        if has(VCLIENT) {
            self.set_geom(3, ph - bottom);
            if has(HCENTER) {
                self.set_geom(0, (pw - w) / 2);
            } else if has(RIGHT) {
                self.set_geom(0, pw - right - w);
                if has(VCENTER) {
                    self.set_geom(1, (ph - h) / 2);
                }
            }
            return;
        }
        if has(HCLIENT) {
            self.set_geom(2, pw - right);
            if has(VCENTER) {
                self.set_geom(1, (ph - h) / 2);
            } else if has(BOTTOM) {
                self.set_geom(1, ph - bottom - h);
                if has(HCENTER) {
                    self.set_geom(0, (pw - w) / 2);
                }
            }
            return;
        }
        if has(CENTER) {
            self.set_geom(0, (pw - w) / 2);
            self.set_geom(1, (ph - h) / 2);
            return;
        }
        if has(VCENTER) && !has(LEFT | RIGHT) {
            self.set_geom(1, (ph - h) / 2);
            return;
        }
        if has(HCENTER) && !has(TOP | BOTTOM) {
            self.set_geom(0, (pw - w) / 2);
            return;
        }
        if has(LEFT) {
            self.set_geom(0, 0);
            if has(VCENTER) {
                self.set_geom(1, (ph - h) / 2);
            }
        }
        if has(TOP) {
            self.set_geom(1, 0);
            if has(HCENTER) {
                self.set_geom(0, (pw - w) / 2);
            }
        }
        if has(RIGHT) {
            self.set_geom(0, pw - right - w);
            if has(VCENTER) {
                self.set_geom(1, (ph - h) / 2);
            }
        }
        if has(BOTTOM) {
            self.set_geom(1, ph - bottom - h);
            if has(HCENTER) {
                self.set_geom(0, (pw - w) / 2);
            }
        }
    }

    /// Lay out this subtree. `parent` is the parent's absolute client
    /// origin and size; the root passes the screen size with
    /// `has_parent == false`.
    pub fn layout(&mut self, origin: (i32, i32), size: (i32, i32), has_parent: bool) {
        self.apply_align(size.0, size.1);
        // UpdateRect (0x7bd220): proportional size, keep inside the parent,
        // then the absolute rectangles. Without a parent the game measures
        // against 0x0.
        let (pw, ph) = if has_parent { size } else { (0, 0) };
        let mut w = self.props.int("width");
        let mut h = self.props.int("height");
        if self.props.bool("parent_proportions") {
            w = self.props.int("of_parent_width") * pw / 100;
            h = self.props.int("of_parent_height") * ph / 100;
            self.set_geom(2, w);
            self.set_geom(3, h);
        }
        let mut left = self.props.int("left");
        let mut top = self.props.int("top");
        self.clamped = false;
        if !self.props.bool_or("can_be_outside", true) {
            let before = (left, top);
            if pw < w + left {
                left = pw - w;
            }
            if ph < h + top {
                top = ph - h;
            }
            left = left.max(0);
            top = top.max(0);
            self.clamped = (left, top) != before;
            self.set_geom(0, left);
            self.set_geom(1, top);
        }
        let x = origin.0 + left;
        let y = origin.1 + top;
        self.client = Rect { x, y, w, h };
        let (lb, tb, rb, bb) = (self.props.int("left_border"), self.props.int("top_border"), self.props.int("right_border"), self.props.int("bottom_border"));
        self.frame = Rect { x: x - lb, y: y - tb, w: w + lb + rb, h: h + tb + bb };
        for c in &mut self.children {
            c.layout((x, y), (w, h), true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comp(align: &str, l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> Component {
        let mut c = Component::new("Panel");
        for (k, v) in [("left", l), ("top", t), ("right", r), ("bottom", b), ("width", w), ("height", h)] {
            c.props.set(k, Value::Int(v));
        }
        c.props.set("align", Value::Str(align.into()));
        c
    }

    fn geom(c: &Component) -> [i32; 4] {
        [c.props.int("left"), c.props.int("top"), c.props.int("width"), c.props.int("height")]
    }

    #[test]
    fn align_flags_parse_like_the_game() {
        use align::*;
        assert_eq!(parse("AL_VCENTER AL_RIGHT"), VCENTER | RIGHT);
        assert_eq!(parse("AL_RIGHTAL_BOTTOM"), RIGHT | BOTTOM);
        assert_eq!(parse("CL_CLIENT"), CLIENT);
        assert_eq!(parse("AL_CLINET"), CLIENT);
        assert_eq!(parse("AL_HLEFT"), NONE);
        assert_eq!(parse("AL_HCLIENT AL_BOTTOM"), HCLIENT | BOTTOM);
        assert_eq!(parse("aL_RIGHT"), RIGHT);
    }

    #[test]
    fn main_menu_panel_matches_saved_layout() {
        // MENU_MAIN panel_window was saved at 568,139 in a 1034x778 root.
        let mut c = comp("AL_VCENTER AL_RIGHT", 568, 139, 55, 0, 411, 499);
        c.apply_align(1034, 778);
        assert_eq!(geom(&c), [568, 139, 411, 499]);
        c.apply_align(1280, 1024);
        assert_eq!(geom(&c), [1280 - 55 - 411, (1024 - 499) / 2, 411, 499]);
        c.props.set("align", Value::Str("AL_NONE".into()));
        c.apply_align(1280, 1024);
        assert_eq!(geom(&c), [568, 139, 411, 499]);
    }

    #[test]
    fn client_variants() {
        let mut c = comp("AL_CLIENT", 5, 6, 0, 0, 10, 10);
        c.apply_align(100, 50);
        assert_eq!(geom(&c), [0, 0, 100, 50]);
        let mut c = comp("AL_HCLIENT AL_BOTTOM", 5, 6, 3, 4, 10, 10);
        c.apply_align(100, 50);
        assert_eq!(geom(&c), [5, 50 - 4 - 10, 97, 10]);
        let mut c = comp("AL_VCLIENT AL_RIGHT", 45, 0, -25, 0, 30, 60);
        c.apply_align(200, 300);
        assert_eq!(geom(&c), [200 + 25 - 30, 0, 30, 300]);
    }
}
