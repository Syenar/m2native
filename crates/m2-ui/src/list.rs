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
//! GUI::ControlsList (0x7ab950; properties 0x79dbe0) [O exe
//! decompile-all, vftables via REA read_bytes]: `panel_orientation` picks
//! an orientation strategy, `VERTICAL` (vftable 0x8cd6b0), `HORIZONTAL`
//! (0x8cd684) or `SYSTEM_SCROLL` (0x8cd6dc), anything else `VERTICAL`
//! (0x7aad30). `VERTICAL` / `HORIZONTAL` lists make the Buttons
//! `scroll_button_prev` / `scroll_button_next` (`button_prev_texture` …,
//! ActionScrollToPrevItem / ActionScrollToNextItem, the wheel
//! ActionMouseScrollItems; 0x79f0d0) shown when `show_scroll_buttons` is
//! set and the lines exceed `size_rows` (`size_columns` for HORIZONTAL;
//! 0x7a25a0); `SYSTEM_SCROLL` lists make a ScrollBar ([`Gui::list_bar`]).
//! An unnamed row is `item` + a counter (0x7a9c40); the selection
//! template is made per row, after it or, with `template_place` `BOTTOM`,
//! moved under it (0x7a9c40 → 0x77b900), and shown while the row is
//! selected (0x7a82d0). `selection_strategy` is NO_SELECTION, CHECKBOX,
//! RADIOGROUP or RADIO_OFF (0x7a82d0); the port's callers keep the
//! selection.
//!
//! [I] The grid (rows top to bottom, `i_item_border` apart, lines of
//! `size_columns`) is read from the layouts; how the game deals items to
//! its columns (0x1958) was not traced. [gap] The prev/next buttons of
//! VERTICAL / HORIZONTAL lists (only `LIST_magic` has textures for them)
//! are not made; `iteration_strategy` CYCLIC, `inversed`, `autoscroll`
//! and `autosize` are not applied.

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

/// A `SYSTEM_SCROLL` list with `show_scroll_buttons` gets a ScrollBar
/// (0x7ab950 → 0x7a70c0) [O].
pub fn has_bar(list: &Component) -> bool {
    list.props.str("panel_orientation").eq_ignore_ascii_case("SYSTEM_SCROLL") && list.props.bool("show_scroll_buttons")
}

/// The first shown item of `n` at bar position `pos`: a step of the bar is
/// one line (0x7a9320 calls the next-line step 0x7a8c60 `pos` times), and
/// stepping stops once the lines left fit (0x7a8c60) [O; I lines of a
/// multi-column list].
fn first_shown(n: usize, geo: &ListGeometry, pos: i32) -> usize {
    let unit = geo.unit();
    let lines = n.div_ceil(unit);
    let shown = geo.rows.div_ceil(unit).max(1);
    (pos.max(0) as usize).min(lines.saturating_sub(shown)) * unit
}

/// Place the rows of a filled list for its position: the shown ones at
/// their slots, the others hidden, and the selection mark at its row.
fn place_rows(list: &mut Component) {
    let Some(geo) = ListGeometry::decode(&list.props.str("list_geometry")) else { return };
    let n = list.props.int("runtime_items_count").max(0) as usize;
    let first = first_shown(n, &geo, list.props.int("current_slider_pos"));
    let sel = list.props.int("list_selected");
    let (sl, st) = (list.props.int("template_selected_left"), list.props.int("template_selected_top"));
    let mut at = None;
    for c in &mut list.children {
        let Some(i) = c.name.strip_prefix("item").and_then(|s| s.parse::<usize>().ok()) else { continue };
        let shown = i >= first && i < first + geo.rows;
        let (left, top) = geo.offset(i.saturating_sub(first));
        c.props.set("left", Value::Int(left));
        c.props.set("top", Value::Int(top));
        c.props.set("visible", Value::Bool(shown));
        if i as i32 == sel {
            at = Some((left, top, shown));
        }
    }
    if let Some(m) = list.children.iter_mut().find(|c| c.name == "item_selected") {
        let (left, top, shown) = at.unwrap_or((0, 0, false));
        m.props.set("left", Value::Int(left + sl));
        m.props.set("top", Value::Int(top + st));
        m.props.set("visible", Value::Bool(shown));
    }
}

/// AND `color` and `font_color` of a row and all in it with `tint`
/// (0x7a62a0 masks the remembered colours) [O].
fn tint_row(gui: &Gui, c: &mut Component, tint: u32) {
    if tint != 0xFFFF_FFFF {
        for k in ["color", "font_color"] {
            if k == "font_color" && c.props.get(k).is_none() {
                continue;
            }
            let v = gui.skin.color(&c.props.str(k)).unwrap_or(0xFFFF_FFFF) & tint;
            c.props.set(k, Value::Str(format!("0x{v:08X}")));
        }
    }
    for ch in &mut c.children {
        tint_row(gui, ch, tint);
    }
}

impl ListGeometry {
    /// Items per scroll step: a line of a row-major grid, else one.
    pub fn unit(&self) -> usize {
        if self.horizontal { self.per_line.max(1) } else { 1 }
    }

    fn encode(&self) -> String {
        format!("{},{},{},{},{}", self.pitch, self.rows, self.horizontal as i32, self.per_line, self.cross)
    }

    fn decode(s: &str) -> Option<ListGeometry> {
        let v: Vec<i32> = s.split(',').filter_map(|x| x.parse().ok()).collect();
        let [pitch, rows, h, per_line, cross] = v[..] else { return None };
        Some(ListGeometry { pitch, rows: rows.max(0) as usize, horizontal: h != 0, per_line: per_line.max(1) as usize, cross })
    }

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

    /// Replace the rows of list `name` with `items`, `selected` marked by
    /// the selection template. `scroll` sets the first shown item (a
    /// multiple of the items per line); `None` keeps the list's own
    /// position (`current_slider_pos`, moved by its scroll bar, see
    /// [`Gui::list_bar`]). A list with a scroll bar keeps every row, the
    /// ones out of view hidden, so the bar can move them
    /// ([`Window::place_list`]); others hold the shown rows only. Each row
    /// and everything in it has `color` and `font_color` ANDed with
    /// `color_selected` or `color_not_selected` (0x7a82d0 → 0x7a31c0,
    /// 0x7a62a0) [O]. Lay the window out again afterwards. False when
    /// there is no such list or template.
    pub fn fill_list(&mut self, gui: &Gui, vfs: &Vfs, name: &str, items: &[ListItem], selected: Option<usize>, scroll: Option<usize>) -> bool {
        let Some(geo) = self.list_geometry(gui, vfs, name) else { return false };
        let Some(list) = self.root.find_mut(name) else { return false };
        let Some(row) = gui.template(vfs, &list.props.str("template_name")) else { return false };
        let sel_tpl = gui.template(vfs, &list.props.str("template_selected"));
        let under = !list.props.str("template_place").eq_ignore_ascii_case("TOP");
        let keep_all = has_bar(list);
        let unit = geo.unit();
        let n = items.len();
        let size = n.saturating_sub(geo.rows) as i32;
        let pos = match scroll {
            Some(s) => (s / unit) as i32,
            None => list.props.int("current_slider_pos"),
        };
        let pos = pos.clamp(0, size.max(0));
        let first = first_shown(n, &geo, pos);
        let tint = |sel: bool| {
            let c = list.props.str(if sel { "color_selected" } else { "color_not_selected" });
            gui.skin.color(&c).unwrap_or(0xFFFF_FFFF)
        };
        let (tint_on, tint_off) = (tint(true), tint(false));
        list.props.set("clip", Value::Bool(true));
        list.props.set("runtime_items_count", Value::Int(n as i32));
        list.props.set("current_slider_pos", Value::Int(pos));
        list.props.set("list_geometry", Value::Str(geo.encode()));
        list.props.set("list_selected", Value::Int(selected.map_or(-1, |s| s as i32)));
        list.children.clear();
        let range = if keep_all { 0..n } else { first..(first + geo.rows).min(n) };
        for (i, item) in items.iter().enumerate().take(range.end).skip(range.start) {
            let mut c = row.clone();
            c.name = format!("item{i}");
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
            tint_row(gui, &mut c, if selected == Some(i) { tint_on } else { tint_off });
            let mark = (selected == Some(i)).then(|| sel_tpl.clone()).flatten().map(|mut s| {
                s.name = "item_selected".into();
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
        place_rows(list);
        true
    }

    /// Show the rows of list `name` from its `current_slider_pos` on (see
    /// [`Window::fill_list`]); lay the window out again afterwards.
    pub fn place_list(&mut self, name: &str) {
        if let Some(list) = self.root.find_mut(name) {
            place_rows(list);
        }
    }

    /// The first item list `name` shows.
    pub fn list_scroll(&self, name: &str) -> usize {
        let Some(list) = self.root.find(name) else { return 0 };
        let Some(geo) = ListGeometry::decode(&list.props.str("list_geometry")) else { return 0 };
        let n = list.props.int("runtime_items_count").max(0) as usize;
        first_shown(n, &geo, list.props.int("current_slider_pos"))
    }

    /// The entry index of the row of list `name` under a point.
    pub fn list_item_at(&self, name: &str, x: i32, y: i32) -> Option<usize> {
        let list = self.root.find(name)?;
        if !list.client.contains(x, y) {
            return None;
        }
        list.children
            .iter()
            .filter(|c| c.visible() && c.client.contains(x, y))
            .find_map(|c| c.name.strip_prefix("item").and_then(|n| n.parse().ok()))
    }

    /// The client rectangle of a component, after layout.
    pub fn rect_of(&self, name: &str) -> Option<Rect> {
        self.root.find(name).map(|c| c.client)
    }
}
