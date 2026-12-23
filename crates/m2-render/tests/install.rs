//! Checks against the player's own install. Each test returns early (and
//! passes) when no install is found; set M2_GAME to point at one.

use m2_render::texture::{decode_dds, TexKind};
use m2_vfs::{Edition, Vfs};
use std::path::Path;

fn vfs() -> Option<Vfs> {
    let dirs = [
        std::env::var("M2_GAME").ok(),
        Some(r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection".to_owned()),
        Some(r"C:\Program Files (x86)\Steam\steamapps\common\Majesty 2 Collection".to_owned()),
    ];
    for d in dirs.into_iter().flatten() {
        if let Ok(v) = Vfs::mount_install(Path::new(&d), Edition::Base) {
            return Some(v);
        }
    }
    eprintln!("no Majesty 2 install found; skipped");
    None
}

#[test]
fn every_material_library_parses() {
    let Some(vfs) = vfs() else { return };
    let r = m2_render::material::check_install(&vfs);
    assert!(r.files > 900, "{} files", r.files);
    assert!(r.failed.is_empty(), "{:?}", &r.failed[..r.failed.len().min(10)]);
    assert!(r.classes.get("Water").copied().unwrap_or(0) > 0);
}

#[test]
fn every_environment_preset_parses() {
    let Some(vfs) = vfs() else { return };
    let all = m2_render::env::check_install(&vfs);
    assert!(all.len() >= 20);
    for (name, r) in &all {
        let e = r.as_ref().unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let d = e.light.direction;
        assert!(((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - 1.0).abs() < 1e-4, "{name}");
        assert!(!e.haze.enable || e.haze.end > e.haze.start, "{name}");
    }
}

#[test]
fn every_dds_texture_decodes() {
    let Some(vfs) = vfs() else { return };
    let (mut ok, mut failed) = (0, Vec::new());
    for name in vfs.names().into_iter().filter(|n| n.ends_with(".dds")) {
        let data = vfs.read(name).unwrap();
        match decode_dds(name, &data) {
            Ok(t) => {
                let faces = if t.kind == TexKind::Cube { 6 } else { 1 };
                assert_eq!(t.mips.len() as u32, faces * t.levels, "{name}");
                ok += 1;
            }
            Err(e) => failed.push(format!("{name}: {e:#}")),
        }
    }
    // One shipped file has a broken header; the game skips it too.
    assert!(failed.len() <= 1, "{failed:?}");
    assert!(ok > 1200, "{ok}");
}

#[test]
fn mp_01_loads_with_water_sky_and_environment() {
    let Some(vfs) = vfs() else { return };
    let s = m2_render::load(&vfs, "map/multiplayer_missions/mp_01", None, &Default::default()).unwrap();
    assert_eq!(s.env.name, "grassland_day_new");
    assert!(s.draws.len() > 1000);
    assert!(s.sky.is_some());
    assert!(s.global_env.is_some());
    assert!(s.draws.iter().any(|d| d.layer == m2_render::scene::Layer::Water));
    assert!(s.haze_rect.is_some());
    let (castle, door) = s.castle.expect("castle");
    assert!((castle.x - 114.9).abs() < 0.01 && (castle.y + 119.42).abs() < 0.01);
    assert!(door.is_some());
}

/// Materials the glow pass draws (`luminosity_glow`) and defs with UV
/// animations that move (`shiftu`/`shiftv` in `{animation {uv ..}}`,
/// scene.dll bone_ani_uv.cpp 0x10025da0); the counts go to docs.
#[test]
fn glow_and_uv_scroll_users() {
    let Some(vfs) = vfs() else { return };
    let (mut glow, mut uv, mut shift) = (Vec::new(), Vec::new(), Vec::new());
    for n in vfs.names() {
        let l = n.to_ascii_lowercase();
        let is_mat = l.ends_with(".material");
        let is_def = l.ends_with(".def") || l.ends_with(".inc");
        if !is_mat && !is_def {
            continue;
        }
        let Ok(b) = vfs.read(n) else { continue };
        let t = String::from_utf8_lossy(&b).to_ascii_lowercase();
        if t.contains("luminosity_glow") {
            glow.push(n.to_owned());
        }
        if is_def && t.contains("{uv ") {
            uv.push(n.to_owned());
            if t.contains("shiftu") || t.contains("shiftv") {
                shift.push(n.to_owned());
            }
        }
    }
    eprintln!("luminosity_glow in {} files: {:?}", glow.len(), &glow[..glow.len().min(12)]);
    eprintln!("uv animations in {} defs, {} with shiftu/shiftv: {:?}", uv.len(), shift.len(), &shift[..shift.len().min(12)]);
}
