//! Dynamic button menus: `GUI::Dynamic::ControlGroupManager`.
//!
//! The action panel of the game window (`place_but_action` inside
//! `PANEL_but_action`) is filled at run time from the control groups in
//! `interface/dynamic/menu/*.xml`, styled by the property blocks of
//! `interface/dynamic/propertyBlocks/propertyBlocks.xml` (both loaded by
//! 0x6281c0; groups parsed by 0x5a9900 / 0x5a93e0).
//!
//! ```xml
//! <controlGroup id="group_a">
//!   <controlsLayout><rectangularLayout columns="4" offset="3"/></controlsLayout>
//!   <Row>
//!     <Button_4 action="DoSomethingAction" stateAction="CheckSomethingAction">
//!       <appearance texture="ICON_ONE" autoTexture="TEX_MASK"
//!                   propertyBlock="block_a" userdata="thing"/>
//!     </Button_4>
//!   </Row>
//! </controlGroup>
//! ```
//!
//! Each `Row` gives four controls, `Button_1`..`Button_4` (name table
//! 0x9bcb28); a missing one is a `DUMMY` that takes its cell but creates no
//! control (0x45b2e0). The rectangular layout (ctor 0x45e4b0, defaults
//! columns 10, offset 0; place 0x45e880) puts the controls left to right,
//! `width + offset` apart, and starts a new line every `columns` controls,
//! `offset` plus the line's tallest control lower. `autoTexture="TEX_MASK"`
//! (0x45c4a0) draws the appearance texture as the icon over the
//! `m2_butaction_state_*` frames.
//!
//! The menu of a selected entity is the group `<raw id>_main` (0x622a10,
//! string 0x8a94fc). Controls are named `<group>_<index>_<action>_dynamic`
//! (0x45b2e0).

use std::collections::HashMap;

use m2_vfs::Vfs;

use crate::widget::{Component, Value};
use crate::xml::{self, Element};

/// `autoTexture` (0x45c4a0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoTexture {
    /// `TEX_SINGLE` (0): the texture is the button's own.
    Single,
    /// `TEX_AUTONAMES` (1).
    AutoNames,
    /// `TEX_MASK` (2): the texture is the icon over the action-button frames.
    Mask,
}

/// One control of a group.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlDef {
    /// `Button_N` index (1..4) and its row.
    pub row: usize,
    pub col: usize,
    pub action: Option<String>,
    pub state_action: Option<String>,
    pub transition: Option<String>,
    pub hide_group_on_deactivate: bool,
    pub next_group_at_active_element: bool,
    pub texture: String,
    pub auto_texture: AutoTexture,
    pub auto_hint: bool,
    pub property_block: Option<String>,
    pub userdata: String,
}

/// A `controlGroup`.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupDef {
    pub id: String,
    pub columns: usize,
    pub offset: i32,
    /// Rows of the group; cells without a control are `None` (DUMMY).
    pub rows: usize,
    pub controls: Vec<ControlDef>,
}

/// A `propertyBlock`: a control class and properties as strings.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PropertyBlock {
    pub class: String,
    pub props: Vec<(String, String)>,
}

/// Every control group and property block.
#[derive(Debug, Clone, Default)]
pub struct Menus {
    pub groups: HashMap<String, GroupDef>,
    pub blocks: HashMap<String, PropertyBlock>,
}

/// The buttons per row (`Button_1`..`Button_4`).
pub const ROW_SLOTS: usize = 4;

fn attr<'a>(e: &'a Element, k: &str) -> Option<&'a str> {
    e.attrs.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
}

fn flag(e: &Element, k: &str) -> bool {
    attr(e, k).is_some_and(|v| v.trim().eq_ignore_ascii_case("true") || v.trim() == "1")
}

fn some(v: Option<&str>) -> Option<String> {
    v.map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned)
}

impl GroupDef {
    /// Parse a `controlGroup` element (0x5a93e0).
    pub fn parse(g: &Element) -> Option<GroupDef> {
        let id = attr(g, "id")?.trim().to_owned();
        let lay = g.child("controlsLayout").and_then(|l| l.child("rectangularLayout"));
        let columns = lay.and_then(|l| attr(l, "columns")).and_then(|v| v.trim().parse().ok()).unwrap_or(10);
        let offset = lay.and_then(|l| attr(l, "offset")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let mut controls = Vec::new();
        let mut rows = 0;
        for (row, r) in g.children_named("Row").enumerate() {
            rows = row + 1;
            for col in 0..ROW_SLOTS {
                let Some(b) = r.child(&format!("Button_{}", col + 1)) else { continue };
                let ap = b.child("appearance");
                let a = |k: &str| ap.and_then(|ap| attr(ap, k));
                let auto_texture = match a("autoTexture").map(str::trim) {
                    Some(t) if t.eq_ignore_ascii_case("TEX_MASK") => AutoTexture::Mask,
                    Some(t) if t.eq_ignore_ascii_case("TEX_AUTONAMES") => AutoTexture::AutoNames,
                    _ => AutoTexture::Single,
                };
                controls.push(ControlDef {
                    row,
                    col,
                    action: some(attr(b, "action")),
                    state_action: some(attr(b, "stateAction")),
                    transition: some(attr(b, "transition")),
                    hide_group_on_deactivate: flag(b, "hideGroupOnDeactivate"),
                    next_group_at_active_element: flag(b, "nextGroupAtActiveElement"),
                    texture: a("texture").unwrap_or("").trim().to_owned(),
                    auto_texture,
                    auto_hint: ap.is_some_and(|ap| flag(ap, "autoHint")),
                    property_block: some(a("propertyBlock")),
                    userdata: a("userdata").unwrap_or("").trim().to_owned(),
                });
            }
        }
        Some(GroupDef { id, columns: columns.max(1), offset, rows, controls })
    }

    /// Top-left of a cell inside the panel (RectangularLayout 0x45e880),
    /// every control `size` square.
    pub fn cell(&self, row: usize, col: usize, size: (i32, i32)) -> (i32, i32) {
        let i = row * ROW_SLOTS + col;
        let (line, at) = (i / self.columns, i % self.columns);
        (at as i32 * (size.0 + self.offset), line as i32 * (size.1 + self.offset))
    }
}

impl Menus {
    /// Parse the menus of one file and add them; a duplicate id keeps the
    /// first (0x5a93e0 warns and skips it).
    pub fn add_file(&mut self, text: &[u8]) {
        let Ok(doc) = xml::parse(text) else { return };
        for g in doc.children_named("controlGroup") {
            if let Some(def) = GroupDef::parse(g) {
                self.groups.entry(def.id.to_ascii_lowercase()).or_insert(def);
            }
        }
    }

    /// Parse `propertyBlocks.xml`.
    pub fn add_blocks(&mut self, text: &[u8]) {
        let Ok(doc) = xml::parse(text) else { return };
        for b in doc.children_named("propertyBlock") {
            let Some(name) = attr(b, "name") else { continue };
            let props = b
                .children_named("property")
                .filter_map(|p| Some((attr(p, "name")?.trim().to_ascii_lowercase(), attr(p, "value").unwrap_or("").to_owned())))
                .collect();
            self.blocks.insert(name.trim().to_ascii_lowercase(), PropertyBlock { class: attr(b, "ctrlClass").unwrap_or("BUTTONWITHTEXT").to_owned(), props });
        }
    }

    /// Load the blocks and every `interface/dynamic/menu/*.xml` (0x6281c0).
    pub fn load(vfs: &Vfs) -> Menus {
        let mut m = Menus::default();
        if let Ok(d) = vfs.read("interface/dynamic/propertyblocks/propertyblocks.xml") {
            m.add_blocks(&d);
        }
        let mut files: Vec<String> = vfs.names().into_iter().filter(|n| n.starts_with("interface/dynamic/menu/") && n.ends_with(".xml")).map(str::to_owned).collect();
        files.sort();
        for f in files {
            if let Ok(d) = vfs.read(&f) {
                m.add_file(&d);
            }
        }
        m
    }

    pub fn group(&self, id: &str) -> Option<&GroupDef> {
        self.groups.get(&id.to_ascii_lowercase())
    }

    /// The control of `c` as the game creates it (0x45b930 + 0x45c4a0):
    /// the property block's properties, then the textures.
    pub fn control(&self, g: &GroupDef, index: usize, c: &ControlDef) -> Component {
        let block = c.property_block.as_deref().and_then(|b| self.blocks.get(&b.to_ascii_lowercase()));
        let mut comp = Component::new(block.map_or("BUTTONWITHTEXT", |b| b.class.as_str()));
        comp.kind = "ButtonWithText".into();
        comp.name = format!("{}_{}_{}_dynamic", g.id, index, c.action.as_deref().or(c.transition.as_deref()).unwrap_or(""));
        for (k, v) in block.map_or(&[][..], |b| b.props.as_slice()) {
            let val = match v.trim().parse::<i32>() {
                Ok(i) => Value::Int(i),
                Err(_) if v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("false") => Value::Bool(v.eq_ignore_ascii_case("true")),
                Err(_) => Value::Str(v.clone()),
            };
            comp.props.set(k, val);
        }
        let (w, h) = (comp.props.get("width").map_or(48, Value::as_int), comp.props.get("height").map_or(48, Value::as_int));
        let (x, y) = g.cell(c.row, c.col, (w, h));
        comp.props.set("left", Value::Int(x));
        comp.props.set("top", Value::Int(y));
        comp.props.set("width", Value::Int(w));
        comp.props.set("height", Value::Int(h));
        comp.props.set("align", Value::Str("AL_NONE".into()));
        match c.auto_texture {
            AutoTexture::Mask => {
                comp.props.set("icon_texture", Value::Str(c.texture.clone()));
                comp.props.set("texture", Value::Str("m2_butaction_state_default".into()));
                comp.props.set("highlight_texture", Value::Str("m2_butaction_state_hilited".into()));
                comp.props.set("down_texture", Value::Str("m2_butaction_state_pressed".into()));
                comp.props.set("disabled_texture", Value::Str("m2_butaction_state_disabled".into()));
            }
            _ => comp.props.set("texture", Value::Str(c.texture.clone())),
        }
        comp.props.set("tag", Value::Str(c.userdata.clone()));
        comp.events.push(("MT_MOUSELCLICK".into(), c.action.clone().unwrap_or_default()));
        comp
    }

    /// The controls of a group, laid out for `place_but_action`.
    pub fn build(&self, g: &GroupDef) -> Vec<Component> {
        g.controls.iter().enumerate().map(|(i, c)| self.control(g, i, c)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MENU: &str = r#"<?xml version="1.0"?>
<controlGroups>
  <controlGroup id="group_a">
    <controlsLayout><rectangularLayout columns="4" offset="3"/></controlsLayout>
    <Row>
      <Button_4 action="DoSomethingAction" stateAction="CheckSomethingAction">
        <appearance texture="ICON_ONE" autoTexture="TEX_MASK" autoHint="false" propertyBlock="block_a" userdata="thing"/>
      </Button_4>
    </Row>
    <Row>
      <Button_1 transition="group_b" hideGroupOnDeactivate="true" nextGroupAtActiveElement="false">
        <appearance texture="ICON_TWO" autoTexture="TEX_MASK" autoHint="true" propertyBlock="block_a"/>
      </Button_1>
    </Row>
  </controlGroup>
  <controlGroup id="group_a"><Row/></controlGroup>
</controlGroups>"#;

    const BLOCKS: &str = r#"<propertyBlocks>
  <propertyBlock name="block_a" ctrlClass="BUTTONWITHTEXT">
    <property name="width" value="48"/><property name="height" value="48"/>
    <property name="text_dy" value="30"/><property name="text_align" value="TAL_RIGHT"/>
    <property name="adjust_bounds" value="true"/>
  </propertyBlock>
</propertyBlocks>"#;

    #[test]
    fn groups_rows_and_cells() {
        let mut m = Menus::default();
        m.add_blocks(BLOCKS.as_bytes());
        m.add_file(MENU.as_bytes());
        let g = m.group("GROUP_A").unwrap();
        assert_eq!((g.columns, g.offset, g.rows), (4, 3, 2));
        assert_eq!(g.controls.len(), 2);
        let up = &g.controls[0];
        assert_eq!((up.row, up.col), (0, 3));
        assert_eq!(up.action.as_deref(), Some("DoSomethingAction"));
        assert_eq!(up.userdata, "thing");
        assert_eq!(up.auto_texture, AutoTexture::Mask);
        let tr = &g.controls[1];
        assert!(tr.hide_group_on_deactivate && !tr.next_group_at_active_element);
        assert_eq!(tr.transition.as_deref(), Some("group_b"));
        // 48 px buttons 3 px apart: Button_4 of row 0 and Button_1 of row 1.
        assert_eq!(g.cell(0, 3, (48, 48)), (153, 0));
        assert_eq!(g.cell(1, 0, (48, 48)), (0, 51));
        let cs = m.build(g);
        assert_eq!(cs[0].props.int("left"), 153);
        assert_eq!(cs[0].props.str("icon_texture"), "ICON_ONE");
        assert_eq!(cs[0].props.str("texture"), "m2_butaction_state_default");
        assert_eq!(cs[0].props.int("text_dy"), 30);
        assert_eq!(cs[0].name, "group_a_0_DoSomethingAction_dynamic");
        assert_eq!(cs[0].events[0].1, "DoSomethingAction");
        assert_eq!(cs[1].props.int("top"), 51);
    }

    #[test]
    fn layout_wraps_at_the_column_count() {
        let g = GroupDef { id: "x".into(), columns: 2, offset: 0, rows: 1, controls: vec![] };
        assert_eq!(g.cell(0, 3, (10, 20)), (10, 20));
    }
}
