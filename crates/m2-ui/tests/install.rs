//! Tests against an installed game. They skip (and pass) when there is no
//! install: set `M2_GAME` to the folder holding Majesty2.exe.

use std::path::PathBuf;

use m2_ui::gui::{check_regions, Gui};
use m2_ui::{Canvas, Input, MouseButton, Painter, Rect, UiEvent};
use m2_vfs::{Edition, Vfs};

fn game() -> Option<PathBuf> {
    let p = std::env::var_os("M2_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection"));
    if p.join("Majesty2.exe").is_file() {
        Some(p)
    } else {
        eprintln!("skipping: no Majesty 2 install at {} (set M2_GAME)", p.display());
        None
    }
}

#[test]
fn every_edition_loads_and_every_window_builds() {
    let Some(g) = game() else { return };
    for ed in [Edition::Base, Edition::Expansion(1), Edition::Expansion(2), Edition::Expansion(3)] {
        let vfs = Vfs::mount_install(&g, ed).unwrap();
        let gui = Gui::load(&vfs).unwrap();
        assert!(gui.skin.windows.len() >= 79, "{ed:?}: {} windows", gui.skin.windows.len());
        assert!(gui.loc.get("UIPROFILE").is_some());
        for name in gui.skin.windows.keys() {
            let w = gui.window(&vfs, name).unwrap_or_else(|e| panic!("{ed:?} {name}: {e}"));
            assert!(w.report.missing_templates.is_empty(), "{ed:?} {name}: {:?}", w.report.missing_templates);
        }
    }
}

#[test]
fn layout_reproduces_the_editor_regions() {
    let Some(g) = game() else { return };
    let vfs = Vfs::mount_install(&g, Edition::Base).unwrap();
    let gui = Gui::load(&vfs).unwrap();
    let (mut total, mut same, mut clamped) = (0, 0, 0);
    for name in gui.skin.windows.keys() {
        let mut w = gui.window(&vfs, name).unwrap();
        let r = check_regions(&mut w);
        total += r.compared;
        same += r.matched;
        clamped += r.clamped;
        // Two list templates were saved while placed inside another window.
        if !name.starts_with("TMP_LIST_CAMPAIGN") && !name.starts_with("TMP_CAMPAIGN_SELECT") {
            assert!(r.other.is_empty(), "{name}: {:?}", r.other);
        }
    }
    assert!(total > 2000, "{total}");
    assert_eq!(total - same - clamped, 6);
}

#[test]
fn main_menu_lays_out_draws_and_routes_a_click() {
    let Some(g) = game() else { return };
    let vfs = Vfs::mount_install(&g, Edition::Base).unwrap();
    let mut gui = Gui::load(&vfs).unwrap();
    let mut win = gui.window(&vfs, "MENU_MAIN").unwrap();
    win.layout(1024, 768);
    let panel = win.root.find("panel_window").unwrap();
    assert_eq!(panel.client, Rect { x: 558, y: 134, w: 411, h: 499 });
    let list = gui.draw(&vfs, &win, (1024, 768));
    assert!(list.quads() > 150);
    let mut canvas = Canvas::new(1024, 768, [0, 0, 0, 0]);
    canvas.paint(&list, &gui.store);
    assert!(canvas.image.rgba.chunks(4).any(|p| p[3] != 0));
    let b = win.root.find("but_campaign").unwrap().client;
    let (x, y) = (b.x + b.w / 2, b.y + b.h / 2);
    let mut events = win.handle(Input::Move { x, y });
    events.extend(win.handle(Input::Down { x, y, button: MouseButton::Left }));
    events.extend(win.handle(Input::Up { x, y, button: MouseButton::Left }));
    assert!(events.contains(&UiEvent::Message {
        component: "but_campaign".into(),
        message: "MT_MOUSELCLICK".into(),
        action: Some("OpenCampaignMenuAction".into()),
    }));
    assert!(events.contains(&UiEvent::Sound("PUSH_BUTTON".into())));
}

#[test]
fn dynamic_menus_load_with_their_textures() {
    let Some(g) = game() else { return };
    let vfs = Vfs::mount_install(&g, Edition::Base).unwrap();
    let gui = Gui::load(&vfs).unwrap();
    let m = m2_ui::dynamic::Menus::load(&vfs);
    assert!(m.blocks.contains_key("action_but"));
    for id in ["castle_main", "castle_build_guild", "guild_warrior_main", "flag_main", "market_main"] {
        assert!(m.group(id).is_some(), "{id}");
    }
    let g = m.group("castle_build_guild").unwrap();
    let raws: Vec<&str> = g.controls.iter().filter(|c| c.action.as_deref() == Some("CastleMenuItemClickAction")).map(|c| c.userdata.as_str()).collect();
    assert!(raws.contains(&"guild_warrior") && raws.contains(&"hall_of_lords"), "{raws:?}");
    // Every icon and frame is a skin texture.
    for c in m.groups.values().flat_map(|g| m.build(g)) {
        for k in ["icon_texture", "texture", "disabled_texture"] {
            let t = c.props.str(k).to_ascii_uppercase();
            if t.is_empty() {
                continue;
            }
            assert!(gui.skin.sets.contains_key(&t) || gui.skin.units.contains_key(&t) || gui.skin.textures.contains_key(&t), "{} {k} {t}", c.name);
        }
    }
}

/// A ScrollText with more text than room shows its bar (0x795d10): the
/// text narrows by the bar's width, the wheel moves it one step (0x7e0120)
/// and the slider can be dragged.
#[test]
fn an_overflowing_scroll_text_shows_and_drives_its_bar() {
    use m2_ui::widget::Component;
    fn find(c: &Component, path: &mut Vec<usize>) -> Option<Vec<usize>> {
        if c.kind.eq_ignore_ascii_case("ScrollText") && c.props.bool_or("scroll_bar_visible", true) {
            return Some(path.clone());
        }
        for (i, ch) in c.children.iter().enumerate() {
            path.push(i);
            if let Some(p) = find(ch, path) {
                return Some(p);
            }
            path.pop();
        }
        None
    }
    let Some(g) = game() else { return };
    let vfs = Vfs::mount_install(&g, Edition::Base).unwrap();
    let mut gui = Gui::load(&vfs).unwrap();
    let mut names: Vec<_> = gui.skin.windows.keys().cloned().collect();
    names.sort();
    let (mut win, path) = names
        .iter()
        .find_map(|n| {
            let w = gui.window(&vfs, n).ok()?;
            let p = find(&w.root, &mut Vec::new())?;
            Some((w, p))
        })
        .expect("a ScrollText with a bar");
    let long = "Lorem ipsum dolor sit amet consectetur adipiscing elit. ".repeat(60);
    win.component_mut(&path).unwrap().props.set("caption", m2_ui::Value::Str(long));
    win.component_mut(&path).unwrap().props.set("visible", m2_ui::Value::Bool(true));
    win.layout(1024, 768);
    let c = win.component(&path).unwrap().clone();
    let (w, bar) = gui.scroll_text_bar(&vfs, &c);
    let g = bar.expect("bar shown");
    assert_eq!(w, c.client.w - g.bar.w);
    assert_eq!(g.bar.x + g.bar.w, c.client.x + c.client.w);
    assert!(g.size > 0);
    assert_eq!(g.slider.y, g.track.y);
    assert!(gui.wheel_scroll_text(&vfs, &mut win, g.bar.x - 5, g.bar.y + 5, -1));
    assert_eq!(win.component(&path).unwrap().props.int("current_slider_pos"), g.step_from(0, 1));
    // Drag the slider to the bottom.
    let (x, y) = (g.slider.x + g.slider.w / 2, g.slider.y + 2);
    let c = win.component(&path).unwrap().clone();
    let g = gui.scroll_text_bar(&vfs, &c).1.unwrap();
    let y = y.max(g.slider.y + 1);
    assert!(gui.scroll_bar_input(&vfs, &mut win, Input::Down { x, y, button: MouseButton::Left }));
    assert!(gui.scroll_bar_input(&vfs, &mut win, Input::Move { x, y: y + 2000 }));
    assert!(gui.scroll_bar_input(&vfs, &mut win, Input::Up { x, y: y + 2000, button: MouseButton::Left }));
    assert_eq!(win.component(&path).unwrap().props.int("current_slider_pos"), g.size);
    // The dec button: one step on the press, size x step_size / 100 more
    // on the click; the highlight texture under the mouse.
    let (x, y) = (g.dec.x + g.dec.w / 2, g.dec.y + g.dec.h / 2);
    assert!(gui.scroll_bar_input(&vfs, &mut win, Input::Down { x, y, button: MouseButton::Left }));
    let after_press = g.step_from(g.size, -1);
    assert_eq!(win.component(&path).unwrap().props.int("current_slider_pos"), after_press);
    assert!(gui.scroll_bar_input(&vfs, &mut win, Input::Up { x, y, button: MouseButton::Left }));
    let after_click = (after_press - g.size * g.step / 100).max(0);
    assert_eq!(win.component(&path).unwrap().props.int("current_slider_pos"), after_click);
    assert_eq!(g.highlight[0], "M2_SCROLL_V_BUTTON_TOP_P");
    assert_eq!(win.input.mouse, Some((x, y)));
}

/// A SYSTEM_SCROLL list with more rows than room shows its ScrollBar
/// beside it (0x7a70c0, 0x7a4e20, 0x7a45c0) and the bar moves the rows
/// (0x7a9320); unselected rows take `color_not_selected` (0x7a82d0).
#[test]
fn an_overflowing_system_scroll_list_shows_and_drives_its_bar() {
    let Some(g) = game() else { return };
    let vfs = Vfs::mount_install(&g, Edition::Base).unwrap();
    let mut gui = Gui::load(&vfs).unwrap();
    let mut names: Vec<_> = gui.skin.windows.keys().cloned().collect();
    names.sort();
    let mut win = names
        .iter()
        .find_map(|n| gui.window(&vfs, n).ok().filter(|w| w.root.find("LIST_Resolution").is_some()))
        .expect("a window with LIST_Resolution");
    let items: Vec<m2_ui::ListItem> = (0..30).map(|i| m2_ui::ListItem::vars(vec![("item_text".into(), m2_ui::Value::Str(format!("mode {i}")))])).collect();
    assert!(win.fill_list(&gui, &vfs, "LIST_Resolution", &items, Some(0), None));
    win.layout(1024, 768);
    let c = win.root.find("LIST_Resolution").unwrap().clone();
    let rows = c.props.int("size_rows") as usize;
    let b = gui.list_bar(&vfs, &c).expect("bar shown");
    assert_eq!(b.bar.x, c.client.x + c.props.int("width") + c.props.int("buttons_border"));
    assert_eq!((b.bar.y, b.bar.h), (c.client.y, c.client.h));
    assert_eq!(b.size, 30 - c.props.int("size_columns").max(1) * rows as i32);
    assert_eq!(b.step, c.props.int("scroll_speed"));
    assert_eq!(b.textures[3], "M2_SCROLL_V_SLIDER");
    assert!(c.find("item0").unwrap().visible() && !c.find(&format!("item{rows}")).unwrap().visible());
    assert_eq!(c.find("item1").unwrap().props.str("color"), "0xFFC0C0C0");
    // The inc button: a step on the press, size x step / 100 more on the click.
    let (x, y) = (b.inc.x + b.inc.w / 2, b.inc.y + b.inc.h / 2);
    assert!(gui.scroll_bar_input(&vfs, &mut win, Input::Down { x, y, button: MouseButton::Left }));
    assert!(gui.scroll_bar_input(&vfs, &mut win, Input::Up { x, y, button: MouseButton::Left }));
    let pos = (b.step_from(0, 1) + b.size * b.step / 100).min(b.size);
    assert_eq!(win.list_scroll("LIST_Resolution"), (pos as usize).min(30 - rows));
    let first = win.list_scroll("LIST_Resolution");
    let l = win.root.find("LIST_Resolution").unwrap();
    assert!(!l.find("item0").unwrap().visible());
    let top = l.find(&format!("item{first}")).unwrap();
    assert!(top.visible() && top.props.int("top") == 0);
    // A refill keeps the position.
    assert!(win.fill_list(&gui, &vfs, "LIST_Resolution", &items, Some(0), None));
    assert_eq!(win.list_scroll("LIST_Resolution"), first);
    // `autoscroll`: a new selection out of view scrolls it to the second
    // of the five rows (0x7a9710: sel + 1 − rows / 2 steps).
    assert!(win.fill_list(&gui, &vfs, "LIST_Resolution", &items, Some(20), None));
    assert_eq!(win.list_scroll("LIST_Resolution"), 20 + 1 - rows / 2);
    // The wheel over the list moves its bar a step per notch.
    win.layout(1024, 768);
    win.input.hover = win.path_of("LIST_Resolution");
    assert!(gui.wheel_scroll_hovered(&vfs, &mut win, 1));
    let c = win.root.find("LIST_Resolution").unwrap().clone();
    let b = gui.list_bar(&vfs, &c).unwrap();
    assert_eq!(win.list_scroll("LIST_Resolution") as i32, b.step_from(20 + 1 - rows as i32 / 2, -1));
}

/// LIST_magic (HORIZONTAL, 13 columns of one) with more spells than
/// columns shows its prev / next Buttons beside it, `buttons_border` (−5)
/// out (0x79f0d0, 0x7a25a0, 0x7a5150), switched by the view (0x79ec50), and
/// a click on next shows the next column (ActionScrollToNextItem).
#[test]
fn a_horizontal_list_scrolls_by_its_buttons() {
    let Some(g) = game() else { return };
    let vfs = Vfs::mount_install(&g, Edition::Base).unwrap();
    let mut gui = Gui::load(&vfs).unwrap();
    let mut win = gui.window(&vfs, "GAME_WINDOW").unwrap();
    let items = vec![m2_ui::ListItem::default(); 15];
    assert!(win.fill_list(&gui, &vfs, "LIST_magic", &items, None, None));
    win.layout(1024, 768);
    let c = win.root.find("LIST_magic").unwrap().clone();
    let geo = win.list_geometry(&gui, &vfs, "LIST_magic").unwrap();
    assert_eq!((geo.cols, geo.rows, geo.col_major), (13, 1, true));
    let b = gui.list_buttons(&vfs, &c).expect("buttons shown");
    assert_eq!(b.on, [false, true]);
    assert_eq!(b.textures[0][0], "M2_SCROLL_HS_BUTTON_LEFT_N");
    let w = 13 * geo.px - c.props.int("item_border");
    assert_eq!((b.prev.x + b.prev.w, b.next.x), (c.client.x - 5, c.client.x + w + 5));
    // A disabled button takes the press but does nothing.
    let (x, y) = (b.prev.x + 1, b.prev.y + 1);
    assert!(gui.scroll_bar_input(&vfs, &mut win, Input::Down { x, y, button: MouseButton::Left }));
    assert!(!gui.scroll_bar_input(&vfs, &mut win, Input::Up { x, y, button: MouseButton::Left }));
    assert_eq!(win.list_scroll("LIST_magic"), 0);
    let (x, y) = (b.next.x + 1, b.next.y + 1);
    assert!(gui.scroll_bar_input(&vfs, &mut win, Input::Down { x, y, button: MouseButton::Left }));
    assert!(gui.scroll_bar_input(&vfs, &mut win, Input::Up { x, y, button: MouseButton::Left }));
    assert_eq!(win.list_scroll("LIST_magic"), 1);
    let c = win.root.find("LIST_magic").unwrap();
    assert!(!c.find("item0").unwrap().visible() && c.find("item13").unwrap().visible());
    assert_eq!(gui.list_buttons(&vfs, c).unwrap().on, [true, true]);
    // Thirteen or fewer spells: no buttons.
    assert!(win.fill_list(&gui, &vfs, "LIST_magic", &items[..13], None, None));
    assert!(gui.list_buttons(&vfs, win.root.find("LIST_magic").unwrap()).is_none());
}
