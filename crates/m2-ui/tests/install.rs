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
