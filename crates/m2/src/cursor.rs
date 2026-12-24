//! The game cursor (GUICursor): `interface/cursor/<name>.ebm` bitmaps
//! (`{bitmap {cursor 1} {Axis X Y} {Frame "x.dds"}}`), drawn over the
//! interface at the mouse with the bitmap's `Axis` as the hot spot; the
//! system cursor is hidden.
//!
//! Which one [O: the names are the exe's (`cursor_flag_attack` ...
//! 0x88865c, `cursor_magic` 0x8aeb2c, static initialisers 0x859940 and
//! 0x86d4d0); I: when each shows]: `busy` while a level loads, the flag
//! cursor while a flag is being placed, `cursor_magic` while a spell
//! waits for its target, `pick` over something to select, else
//! `default`.

use std::collections::{HashMap, HashSet};

use m2_ui::{DrawCmd, Image, Rect};
use m2_vfs::Vfs;

/// A cursor bitmap and its hot spot.
#[derive(Debug, Clone)]
pub struct Bitmap {
    pub image: Image,
    pub axis: (i32, i32),
}

/// Read `interface/cursor/<name>.ebm` and its frame.
pub fn load(vfs: &Vfs, name: &str) -> Option<Bitmap> {
    let ebm = vfs.read(&format!("interface/cursor/{name}.ebm")).ok()?;
    let root = m2_game::sdl::parse(&ebm).ok()?;
    let bitmap = root.iter().find(|n| n.name.eq_ignore_ascii_case("bitmap"))?;
    let frame = m2_game::sdl::str_of(bitmap, "Frame")?;
    let axis = m2_game::sdl::child(bitmap, "Axis").map_or((0, 0), |a| {
        let v = |i: usize| a.value(i).and_then(|v| match v {
            m2_sdl::Value::Int(n) => Some(*n as i32),
            m2_sdl::Value::Float(f) => Some(*f as i32),
            _ => None,
        });
        (v(0).unwrap_or(0), v(1).unwrap_or(0))
    });
    let data = vfs.read(&format!("interface/cursor/{frame}")).ok()?;
    let image = Image::decode(&data).ok()?;
    Some(Bitmap { image, axis })
}

/// Painter key of a cursor's picture.
pub fn key(name: &str) -> String {
    format!("cursor/{name}")
}

#[derive(Default)]
pub struct Cursors {
    cache: HashMap<String, Option<Bitmap>>,
    uploaded: HashSet<String>,
}

impl Cursors {
    pub fn get(&mut self, vfs: &Vfs, name: &str) -> Option<&Bitmap> {
        self.cache.entry(name.to_owned()).or_insert_with(|| load(vfs, name).or_else(|| load(vfs, "default"))).as_ref()
    }

    /// The draw command of cursor `name` at `at` (window pixels); the
    /// picture goes to the painter the first time (`upload`).
    pub fn cmd(&mut self, vfs: &Vfs, name: &str, at: (f64, f64), size: (u32, u32), mut upload: impl FnMut(&str, &Image)) -> Option<DrawCmd> {
        let b = self.get(vfs, name)?.clone();
        let k = key(name);
        if self.uploaded.insert(k.clone()) {
            upload(&k, &b.image);
        }
        let (x, y) = (at.0 as f32 - b.axis.0 as f32, at.1 as f32 - b.axis.1 as f32);
        let dst = [x, y, x + b.image.width as f32, y + b.image.height as f32];
        Some(DrawCmd::Image { key: k, dst, clip: Rect { x: 0, y: 0, w: size.0 as i32, h: size.1 as i32 } })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_cursor_bitmaps() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        for n in ["default", "pick", "busy", "cursor_magic", "cursor_flag_attack", "cursor_flag_protect", "cursor_flag_fear", "cursor_flag_explore"] {
            let b = load(&vfs, n).unwrap_or_else(|| panic!("{n}"));
            assert!(b.image.width >= 16 && b.image.height >= 16, "{n}");
        }
        assert_eq!(load(&vfs, "cursor_flag_attack").unwrap().axis, (4, 4));
    }
}
