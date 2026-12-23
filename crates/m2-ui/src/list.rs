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
    /// Row variables set through the row template's link table (the game
    /// sets per-item properties with FUN_0045f290); a name no link names
    /// becomes a property of the row itself (`tag`).
    pub vars: Vec<(String, Value)>,
}

impl ListItem {
    pub fn caption(child: &str, text: impl Into<String>) -> ListItem {
        ListItem { captions: vec![(child.to_owned(), text.into())], textures: Vec::new(), vars: Vec::new() }
    }

    /// A row set only through its template's link table.
    pub fn vars(vars: Vec<(String, Value)>) -> ListItem {
        ListItem { captions: Vec::new(), textures: Vec::new(), vars }
    }
}

/// Where the rows of a filled list are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListGeometry {
    /// Row height (width in a horizontal list) plus the gap.
    pub pitch: i32,
    /// Items shown at once (`lines` × `per_line`).
    pub rows: usize,
    /// Rows go left to right.
    pub horizontal: bool,
    /// Items per line: columns of a row-major list, rows of a
    /// column-major (`VERTICAL`) one.
    pub per_line: usize,
    /// Pitch across lines.
    pub cross: i32,
}

impl ListGeometry {
    /// Offset of the `k`-th shown item from the list's corner.
    pub fn offset(&self, k: usize) -> (i32, i32) {
        let (line, at) = ((k / self.per_line) as i32, (k % self.per_line) as i32);
        if self.horizontal {
            (at * self.pitch, line * self.cross)
        } else {
            (line * self.cross, at * self.pitch)
        }
    }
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
    /// The geometry of list `name`: a grid of its row template's size plus
    /// `i_item_border`. `s_panel_orientation` `VERTICAL` fills columns of
    /// `i_size_rows` items; `HORIZONTAL` and `SYSTEM_SCROLL` fill rows of
    /// `i_size_columns` items (the hero list: 4 × 5, the magic panel: one
    /// row) [I: read from the layouts]. Both counts are kept to what the
    /// list's rectangle holds.
    pub fn list_geometry(&self, gui: &Gui, vfs: &Vfs, name: &str) -> Option<ListGeometry> {
        let list = self.root.find(name)?;
        let t = gui.template(vfs, &list.props.str("template_name"))?;
        let column_major = list.props.str("panel_orientation").eq_ignore_ascii_case("VERTICAL");
        let border = list.props.int("item_border");
        let px = (t.props.int("width") + border).max(1);
        let py = (t.props.int("height") + border).max(1);
        // The gap follows each item but the last.
        let fit_x = ((list.props.int("width") + border) / px).max(1) as usize;
        let fit_y = ((list.props.int("height") + border) / py).max(1) as usize;
        let want = |k: &str, fit: usize| match list.props.int(k) {
            c if c > 0 => (c as usize).min(fit),
            _ => fit,
        };
        let cols = if list.props.int("size_columns") > 0 { want("size_columns", fit_x) } else { 1 };
        let rows = want("size_rows", fit_y);
        if column_major {
            // Columns of `rows` items, as many columns as fit.
            let ncols = list.props.int("size_columns").max(1) as usize;
            return Some(ListGeometry { pitch: py, rows: rows * ncols.min(fit_x), horizontal: false, per_line: rows, cross: px });
        }
        let horizontal = list.props.str("panel_orientation").eq_ignore_ascii_case("HORIZONTAL");
        if horizontal && list.props.int("size_columns") <= 0 {
            return Some(ListGeometry { pitch: px, rows: fit_x, horizontal: true, per_line: fit_x, cross: py });
        }
        if cols <= 1 && !horizontal {
            return Some(ListGeometry { pitch: py, rows, horizontal: false, per_line: rows, cross: px });
        }
        let lines = if horizontal && list.props.int("size_rows") <= 0 { 1 } else { rows };
        Some(ListGeometry { pitch: px, rows: cols * lines, horizontal: true, per_line: cols, cross: py })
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
            let (left, top) = geo.offset(i - scroll);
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
            for (k, v) in &item.vars {
                if !c.set_var(k, v.clone()) {
                    c.props.set(&k.to_ascii_lowercase(), v.clone());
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
