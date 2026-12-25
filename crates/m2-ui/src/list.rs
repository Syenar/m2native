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
//! Items live in columns (+0x1958, a vector of deques). AddItem
//! (0x7ac7a0) appends to the last column and asks for a new deal
//! (vt+0x88 = 0x7ac320), which takes every item in order (0x7ab3d0 sorts
//! them by the number after `item`, SortItemsByName 0x640280) and deals
//! them round `size_columns` columns (VERTICAL, SYSTEM_SCROLL) or into
//! columns of `size_rows` (HORIZONTAL); the placement (vt+0x84 =
//! 0x7a27a0) shows columns from +0x1a30 and rows from +0x1a34, a
//! template's size plus `item_border` apart ([`ListGeometry`]) [O].
//! The iterator (0x7a2440) is CYCLIC only for a list of fewer than two
//! columns; `inversed` counts rows from the bottom and swaps the steps;
//! `autoscroll` scrolls a program's new selection into view (0x7a9710);
//! `autosize` fits the rows to the parent (0x7ad190);
//! `program_selection_only` keeps a click from selecting (0x7a9220 sets
//! the row's flags only for a program's selection, kind 3, or when the
//! property is off; the port's callers own the selection and no caller
//! selects LIST_event_log / LIST_chat_log, the two lists that set it) [O].
//! The prev/next buttons of VERTICAL / HORIZONTAL lists are
//! [`Gui::list_buttons`]; they take [`Window::list_step`].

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

/// Where the rows of a filled list are: the game's columns (0x1958, a
/// vector of deques) as dealt by 0x7ac320 [O]. A `VERTICAL` or
/// `SYSTEM_SCROLL` list has `size_columns` columns and deals item `k` to
/// column `k % cols`, so it reads in rows of `cols` and scrolls by rows; a
/// `HORIZONTAL` one fills columns of `size_rows` items (item `k` in column
/// `k / rows`) and scrolls by columns. A line is the unit of scrolling: a
/// row, or a column of a `HORIZONTAL` list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListGeometry {
    /// Item width plus `item_border`.
    pub px: i32,
    /// Item height plus `item_border`.
    pub py: i32,
    /// Columns shown (`size_columns`).
    pub cols: usize,
    /// Rows shown (`size_rows`).
    pub rows: usize,
    /// `HORIZONTAL`: columns of `rows` items, scrolled by columns.
    pub col_major: bool,
    /// `inversed`: rows count from the bottom (0x7a27a0) and the scroll
    /// steps swap (0x7a8c60).
    pub inversed: bool,
    /// `iteration_strategy` `CYCLIC` on a list of one column (0x7a2440):
    /// a step rotates the items round instead of moving the view.
    pub cyclic: bool,
}

/// A `SYSTEM_SCROLL` list with `show_scroll_buttons` gets a ScrollBar
/// (0x7ab950 → 0x7a70c0) [O].
pub fn has_bar(list: &Component) -> bool {
    list.props.str("panel_orientation").eq_ignore_ascii_case("SYSTEM_SCROLL") && list.props.bool("show_scroll_buttons")
}

/// The first shown item of `n` at bar position `pos`: a step of the bar is
/// one line (0x7a9320 calls the next-line step 0x7a8c60 `pos` times), and
/// stepping stops once the lines left fit (0x79eea0, 0x79ef50) [O]. A
/// cyclic list's `pos` is how far its items are rotated (0x7a6e50).
pub(crate) fn first_shown(n: usize, geo: &ListGeometry, pos: i32) -> usize {
    if geo.cyclic {
        return if n == 0 { 0 } else { pos.max(0) as usize % n };
    }
    let lines = n.div_ceil(geo.unit());
    (pos.max(0) as usize).min(lines.saturating_sub(geo.lines_shown())) * geo.unit()
}

/// The highest position of a list of `n` items (one past it for a cyclic
/// list, whose position wraps).
pub(crate) fn last_pos(n: usize, geo: &ListGeometry) -> i32 {
    if geo.cyclic {
        return n.saturating_sub(1) as i32;
    }
    n.div_ceil(geo.unit()).saturating_sub(geo.lines_shown()) as i32
}

/// Place the rows of a filled list for its position: the shown ones at
/// their slots, the others hidden, and the selection mark at its row.
fn place_rows(list: &mut Component) {
    let Some(geo) = ListGeometry::decode(&list.props.str("list_geometry")) else { return };
    let n = list.props.int("runtime_items_count").max(0) as usize;
    let pos = list.props.int("current_slider_pos").max(0) as usize;
    let line = first_shown(n, &geo, pos as i32) / geo.unit();
    let sel = list.props.int("list_selected");
    let (sl, st) = (list.props.int("template_selected_left"), list.props.int("template_selected_top"));
    let mut at = None;
    for c in &mut list.children {
        let Some(i) = c.name.strip_prefix("item").and_then(|s| s.parse::<usize>().ok()) else { continue };
        // A cyclic list's steps move items round its one column; the view
        // stays (0x7a6e50 / 0x7a6f80) [O].
        let (k, view) = if geo.cyclic && n > 0 { ((i + n - pos % n) % n, 0) } else { (i, line) };
        let (col, row) = geo.cell(k);
        let ((left, top), shown) = geo.place(col, row, view);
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

/// Whether selecting item `s` scrolls the list to it: `autoscroll` lists of
/// one row or one column (0x7a9710 leaves others) whose newly selected row
/// is out of view (0x7aa210 calls 0x7a9710 for a program's selection when
/// the row is hidden) [O; I the port's callers select as the program].
fn autoscroll(list: &Component, geo: &ListGeometry, n: usize, s: usize, pos: i32) -> bool {
    if !list.props.bool("autoscroll") || s >= n || geo.cyclic {
        return false;
    }
    if list.props.int("size_columns") > 1 && list.props.int("size_rows") > 1 {
        return false;
    }
    let first = first_shown(n, geo, pos);
    let (c, r) = geo.cell(s);
    !geo.place(c, r, first / geo.unit()).1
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
    /// Items shown at once.
    pub fn shown(&self) -> usize {
        self.cols * self.rows
    }

    /// Items per line.
    pub fn unit(&self) -> usize {
        (if self.col_major { self.rows } else { self.cols }).max(1)
    }

    /// Lines shown at once.
    pub fn lines_shown(&self) -> usize {
        (if self.col_major { self.cols } else { self.rows }).max(1)
    }

    fn encode(&self) -> String {
        format!("{},{},{},{},{},{},{}", self.px, self.py, self.cols, self.rows, self.col_major as i32, self.inversed as i32, self.cyclic as i32)
    }

    pub(crate) fn decode(s: &str) -> Option<ListGeometry> {
        let v: Vec<i32> = s.split(',').filter_map(|x| x.parse().ok()).collect();
        let [px, py, cols, rows, cm, inv, cyc] = v[..] else { return None };
        Some(ListGeometry { px, py, cols: cols.max(1) as usize, rows: rows.max(1) as usize, col_major: cm != 0, inversed: inv != 0, cyclic: cyc != 0 })
    }

    /// Column and row of item `k` (0x7ac320) [O].
    pub fn cell(&self, k: usize) -> (usize, usize) {
        if self.col_major { (k / self.unit(), k % self.unit()) } else { (k % self.unit(), k / self.unit()) }
    }

    /// Offset from the list's corner of the item in column `c`, row `r`
    /// with the view at line `pos`, and whether it is shown: columns
    /// `off_c .. off_c + cols` and rows `off_r .. off_r + rows` show, and an
    /// `inversed` list puts row `r` at `rows − 1 − r − off_r` (0x7a27a0)
    /// [O].
    pub fn place(&self, c: usize, r: usize, pos: usize) -> ((i32, i32), bool) {
        let (oc, or) = if self.col_major { (pos, 0) } else { (0, pos) };
        let shown = c >= oc && c < oc + self.cols && r >= or && r < or + self.rows;
        let row = if self.inversed { self.rows as i32 - 1 - r as i32 } else { r as i32 } - or as i32;
        (((c as i32 - oc as i32) * self.px, row * self.py), shown)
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
    /// The geometry of list `name` (see [`ListGeometry`]): items of its row
    /// template's size plus `i_item_border`, `i_size_columns` ×
    /// `i_size_rows` of them shown, whatever the list's layout rectangle
    /// holds: the game sizes the list to its shown items (0x7a27a0 sets
    /// `width` to min(columns, `size_columns`) × (item + border) − border
    /// and `height` likewise) [O], so nothing is cut off. [I] the port keeps
    /// the layout rectangle and does not clip the rows to it; a count of 0
    /// or less takes what the rectangle holds. With `autosize` (0x7ad190) the list
    /// takes its parent's height, or width when `HORIZONTAL`, and as many
    /// rows (columns) as (parent + border) / (item + border) − 1, at least
    /// one [O; I the component at +0x58 is the parent].
    pub fn list_geometry(&self, gui: &Gui, vfs: &Vfs, name: &str) -> Option<ListGeometry> {
        let list = self.root.find(name)?;
        let t = gui.template(vfs, &list.props.str("template_name"))?;
        let col_major = list.props.str("panel_orientation").eq_ignore_ascii_case("HORIZONTAL");
        let border = list.props.int("item_border");
        let px = (t.props.int("width") + border).max(1);
        let py = (t.props.int("height") + border).max(1);
        // The gap follows each item but the last.
        let fit_x = ((list.props.int("width") + border) / px).max(1) as usize;
        let fit_y = ((list.props.int("height") + border) / py).max(1) as usize;
        let (sc, sr) = (list.props.int("size_columns"), list.props.int("size_rows"));
        let mut cols = if sc > 0 { sc as usize } else if col_major { fit_x } else { 1 };
        let mut rows = if sr > 0 { sr as usize } else if col_major { 1 } else { fit_y };
        if list.props.bool("autosize") {
            let parent = self.path_of(name).and_then(|mut p| {
                p.pop()?;
                self.component(&p)
            });
            if let Some(par) = parent {
                let (pw, ph) = if par.client.w > 0 || par.client.h > 0 { (par.client.w, par.client.h) } else { (par.props.int("width"), par.props.int("height")) };
                let fit = |whole: i32, pitch: i32| ((whole + border) / pitch - 1).max(1) as usize;
                if col_major {
                    cols = fit(pw, px);
                } else {
                    rows = fit(ph, py);
                }
            }
        }
        // CYCLIC iterates only a list of fewer than two columns (0x7a2440);
        // a HORIZONTAL one has that only while it holds at most a column,
        // which then has nothing to scroll [I].
        let cyclic = list.props.str("iteration_strategy").eq_ignore_ascii_case("CYCLIC") && !col_major && sc <= 1;
        Some(ListGeometry { px, py, cols, rows, col_major, inversed: list.props.bool("inversed"), cyclic })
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
        // Rows a bar, a step or a scroll button can bring into view are kept.
        let keep_all = has_bar(list) || geo.cyclic || list.props.bool("show_scroll_buttons");
        let unit = geo.unit();
        let n = items.len();
        // The bar's size is in items (0x7a45c0), its steps in lines.
        let size = (n.saturating_sub(geo.shown()) as i32).max(last_pos(n, &geo));
        let pos = match scroll {
            Some(s) => (s / unit) as i32,
            None => {
                let pos = list.props.int("current_slider_pos");
                match selected {
                    Some(s) if list.props.int("list_selected") != s as i32 && autoscroll(list, &geo, n, s, pos) => {
                        // 0x7a9710: from the top, `s` + 1 − lines / 2 steps.
                        (s as i32 + 1 - geo.lines_shown() as i32 / 2).clamp(0, last_pos(n, &geo))
                    }
                    _ => pos,
                }
            }
        };
        let pos = if geo.cyclic && n > 0 { pos.rem_euclid(n as i32) } else { pos.clamp(0, size.max(0)) };
        let first = first_shown(n, &geo, pos);
        let tint = |sel: bool| {
            let c = list.props.str(if sel { "color_selected" } else { "color_not_selected" });
            gui.skin.color(&c).unwrap_or(0xFFFF_FFFF)
        };
        let (tint_on, tint_off) = (tint(true), tint(false));
        list.props.set("runtime_items_count", Value::Int(n as i32));
        list.props.set("current_slider_pos", Value::Int(pos));
        list.props.set("list_geometry", Value::Str(geo.encode()));
        list.props.set("list_selected", Value::Int(selected.map_or(-1, |s| s as i32)));
        list.children.clear();
        let range = if keep_all { 0..n } else { first..(first + geo.shown()).min(n) };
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

    /// ActionScrollToNextItem / ActionScrollToPrevItem (0x7a93e0 → 0x7a8c60,
    /// 0x7a93b0 → 0x7a8980): one line on, or back; an `inversed` list
    /// swaps the two (0x7a8c60 picks the iterator's +4 or +8). The normal
    /// iterator (vftable 0x8cd7c8: 0x79ef50 back, 0x79eea0 on) stops at
    /// the ends; the cyclic one (0x8cd7dc: 0x7a6f80, 0x7a6e50) moves the
    /// last item of the column to its front, or the first to its end [O].
    /// Lay the window out again afterwards. Returns whether anything
    /// moved.
    pub fn list_step(&mut self, name: &str, forward: bool) -> bool {
        let Some(list) = self.root.find_mut(name) else { return false };
        let Some(geo) = ListGeometry::decode(&list.props.str("list_geometry")) else { return false };
        let n = list.props.int("runtime_items_count").max(0) as usize;
        let old = list.props.int("current_slider_pos");
        let d = if forward != geo.inversed { 1 } else { -1 };
        let pos = if geo.cyclic {
            if n == 0 {
                return false;
            }
            (old + d).rem_euclid(n as i32)
        } else {
            // A bar may hold a position past the last line; step from the
            // line shown.
            (first_shown(n, &geo, old) / geo.unit()) as i32 + d
        };
        let pos = if geo.cyclic { pos } else { pos.clamp(0, last_pos(n, &geo)) };
        if pos == old || (!geo.cyclic && pos as usize * geo.unit() == first_shown(n, &geo, old)) {
            return false;
        }
        list.props.set("current_slider_pos", Value::Int(pos));
        place_rows(list);
        true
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

#[cfg(test)]
mod tests {
    use super::*;

    fn list(geo: ListGeometry, n: usize) -> Window {
        let mut l = Component::new("ControlsList");
        l.name = "L".into();
        l.props.set("list_geometry", Value::Str(geo.encode()));
        l.props.set("runtime_items_count", Value::Int(n as i32));
        l.props.set("list_selected", Value::Int(-1));
        for i in 0..n {
            let mut c = Component::new("Panel");
            c.name = format!("item{i}");
            l.children.push(c);
        }
        let mut root = Component::new("Panel");
        root.children.push(l);
        Window { name: "T".into(), path: String::new(), root, report: Default::default(), input: Default::default() }
    }

    fn at(w: &Window, i: usize) -> Option<(i32, i32)> {
        let c = w.root.find(&format!("item{i}")).unwrap();
        c.visible().then(|| (c.props.int("left"), c.props.int("top")))
    }

    const G: ListGeometry = ListGeometry { px: 10, py: 20, cols: 3, rows: 2, col_major: false, inversed: false, cyclic: false };

    /// 0x7ac320 deals a VERTICAL / SYSTEM_SCROLL list round its
    /// `size_columns` columns: rows of three, scrolled by rows.
    #[test]
    fn rows_of_columns_scroll_by_rows() {
        let mut w = list(G, 8);
        w.place_list("L");
        assert_eq!((at(&w, 1), at(&w, 4), at(&w, 6)), (Some((10, 0)), Some((10, 20)), None));
        assert!(w.list_step("L", true));
        assert_eq!((at(&w, 0), at(&w, 3), at(&w, 7)), (None, Some((0, 0)), Some((10, 20))));
        assert_eq!(w.list_scroll("L"), 3);
        assert!(!w.list_step("L", true), "the last row is in view");
        assert!(w.list_step("L", false));
        assert_eq!(w.list_scroll("L"), 0);
    }

    /// A HORIZONTAL list fills columns of `size_rows` and scrolls by
    /// columns.
    #[test]
    fn horizontal_lists_fill_columns() {
        let g = ListGeometry { cols: 2, col_major: true, ..G };
        let mut w = list(g, 7);
        w.place_list("L");
        assert_eq!((at(&w, 1), at(&w, 3), at(&w, 4)), (Some((0, 20)), Some((10, 20)), None));
        assert!(w.list_step("L", true));
        assert_eq!((at(&w, 1), at(&w, 2), at(&w, 5)), (None, Some((0, 0)), Some((10, 20))));
    }

    /// `inversed` counts rows from the bottom and swaps the steps.
    #[test]
    fn inversed_lists_count_from_the_bottom() {
        let g = ListGeometry { cols: 1, rows: 3, inversed: true, ..G };
        let mut w = list(g, 5);
        w.place_list("L");
        assert_eq!((at(&w, 0), at(&w, 2), at(&w, 3)), (Some((0, 40)), Some((0, 0)), None));
        assert!(!w.list_step("L", true), "on is back for an inversed list");
        assert!(w.list_step("L", false));
        assert_eq!(w.list_scroll("L"), 1);
    }

    /// A CYCLIC list of one column rotates its items round.
    #[test]
    fn cyclic_lists_rotate() {
        let g = ListGeometry { cols: 1, cyclic: true, ..G };
        let mut w = list(g, 3);
        w.place_list("L");
        assert!(w.list_step("L", true));
        assert_eq!((at(&w, 1), at(&w, 2), at(&w, 0)), (Some((0, 0)), Some((0, 20)), None));
        assert!(w.list_step("L", false) && w.list_step("L", false));
        assert_eq!((at(&w, 2), at(&w, 0), at(&w, 1)), (Some((0, 0)), Some((0, 20)), None));
    }
}
