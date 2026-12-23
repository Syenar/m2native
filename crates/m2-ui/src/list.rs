//! `ControlsList` filled at run time: the mission list, the save lists.
//!
//! A `ControlsList` names its row template in its layout: `s_template_name`
//! (`TMP_LIST_MISSION`), the selection's template `s_template_selected`
//! (`TMP_SELECT_MISSION`, a glow) with `i_template_selected_left/top` and
//! `s_template_place` (`BOTTOM`: under the row), the gap between rows
//! `i_item_border` and the rows shown `i_size_rows`. The game adds one row
//! per entry and names the rows `item<N>` (the editor's `s_last_item_name`
//! is `item11`). The list scrolls by whole rows. A list with
//! `s_panel_orientation` `HORIZONTAL` (the magic panel's `LIST_magic`) puts
//! its rows left to right, `i_size_columns` of them [I].
//!
//! [I] The row stacking (top to bottom, `i_item_border` apart) and the
//! selection drawn as the selected template under the row are read from
//! the layout properties; the list's own code (GUI::ControlsList) was not
//! traced line by line.

use m2_vfs::Vfs;

use crate::gui::{Gui, Window};
use crate::widget::{BuildReport, Component, Rect, Value};

/// One row: captions for named children of the row template.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListItem {
    pub captions: Vec<(String, String)>,
    /// Textures for named children of the row template.
    pub textures: Vec<(String, String)>,
}

impl ListItem {
    pub fn caption(child: &str, text: impl Into<String>) -> ListItem {
        ListItem { captions: vec![(child.to_owned(), text.into())], textures: Vec::new() }
    }
}

/// Where the rows of a filled list are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListGeometry {
    /// Row height (width in a horizontal list) plus the gap.
    pub pitch: i32,
    /// Rows that fit.
    pub rows: usize,
    /// Rows go left to right.
    pub horizontal: bool,
}

impl Gui {
    /// A template by name: `templates.xml`, else a window layout of that
    /// name (the list rows `TMP_LIST_MISSION`, `TMP_SELECT_MISSION` ship as
    /// layouts in the window registry).
    pub fn template(&self, vfs: &Vfs, name: &str) -> Option<Component> {
        if name.trim().is_empty() {
            return None;
        }
        if let Some(e) = self.skin.templates.get(&name.to_ascii_uppercase()) {
            let mut report = BuildReport::default();
            return Some(Component::build(e, &self.skin, &mut report));
        }
        self.window(vfs, name).ok().map(|w| w.root)
    }
}

impl Window {
    /// The geometry of list `name` (its row template's height plus
    /// `i_item_border`, and the rows its height holds).
    pub fn list_geometry(&self, gui: &Gui, vfs: &Vfs, name: &str) -> Option<ListGeometry> {
        let list = self.root.find(name)?;
        let t = gui.template(vfs, &list.props.str("template_name"))?;
        let horizontal = list.props.str("panel_orientation").eq_ignore_ascii_case("HORIZONTAL");
        if horizontal {
            let pitch = (t.props.int("width") + list.props.int("item_border")).max(1);
            let fit = (list.props.int("width") / pitch).max(1) as usize;
            let rows = match list.props.int("size_columns") {
                c if c > 0 => (c as usize).min(fit),
                _ => fit,
            };
            return Some(ListGeometry { pitch, rows, horizontal });
        }
        let pitch = (t.props.int("height") + list.props.int("item_border")).max(1);
        let fit = (list.props.int("height") / pitch).max(1) as usize;
        let rows = match list.props.int("size_rows") {
            r if r > 0 => (r as usize).min(fit.max(1)),
            _ => fit,
        };
        Some(ListGeometry { pitch, rows, horizontal })
    }

    /// Replace the rows of list `name` with `items`, showing rows from
    /// `scroll` on, `selected` marked by the selection template. Lay the
    /// window out again afterwards. False when there is no such list or
    /// template.
    pub fn fill_list(&mut self, gui: &Gui, vfs: &Vfs, name: &str, items: &[ListItem], selected: Option<usize>, scroll: usize) -> bool {
        let Some(geo) = self.list_geometry(gui, vfs, name) else { return false };
        let Some(list) = self.root.find_mut(name) else { return false };
        let Some(row) = gui.template(vfs, &list.props.str("template_name")) else { return false };
        let sel_tpl = gui.template(vfs, &list.props.str("template_selected"));
        let (sl, st) = (list.props.int("template_selected_left"), list.props.int("template_selected_top"));
        let under = !list.props.str("template_place").eq_ignore_ascii_case("TOP");
        list.props.set("clip", Value::Bool(true));
        list.children.clear();
        for (i, item) in items.iter().enumerate().skip(scroll).take(geo.rows) {
            let off = (i - scroll) as i32 * geo.pitch;
            let (left, top) = if geo.horizontal { (off, 0) } else { (0, off) };
            let mut c = row.clone();
            c.name = format!("item{i}");
            c.props.set("left", Value::Int(left));
            c.props.set("top", Value::Int(top));
            c.props.set("align", Value::Str("AL_NONE".into()));
            for (child, text) in &item.captions {
                if let Some(t) = c.find_mut(child) {
                    t.props.set("caption", Value::Str(text.clone()));
                }
            }
            for (child, tex) in &item.textures {
                if let Some(t) = c.find_mut(child) {
                    t.props.set("texture", Value::Str(tex.clone()));
                }
            }
            let mark = (selected == Some(i)).then(|| sel_tpl.clone()).flatten().map(|mut s| {
                s.name = "item_selected".into();
                s.props.set("left", Value::Int(left + sl));
                s.props.set("top", Value::Int(top + st));
                s.props.set("align", Value::Str("AL_NONE".into()));
                s.props.set("mouse_transparent", Value::Bool(true));
                s
            });
            match (mark, under) {
                (Some(m), true) => {
                    list.children.push(m);
                    list.children.push(c);
                }
                (Some(m), false) => {
                    list.children.push(c);
                    list.children.push(m);
                }
                (None, _) => list.children.push(c),
            }
        }
        true
    }

    /// The entry index of the row of list `name` under a point.
    pub fn list_item_at(&self, name: &str, x: i32, y: i32) -> Option<usize> {
        let list = self.root.find(name)?;
        if !list.client.contains(x, y) {
            return None;
        }
        list.children
            .iter()
            .filter(|c| c.client.contains(x, y))
            .find_map(|c| c.name.strip_prefix("item").and_then(|n| n.parse().ok()))
    }

    /// The client rectangle of a component, after layout.
    pub fn rect_of(&self, name: &str) -> Option<Rect> {
        self.root.find(name).map(|c| c.client)
    }
}
