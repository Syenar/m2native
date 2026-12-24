//! The options window's value controls: `OptionsSlider` (a track with
//! dents at its `s_option_values`, a truck on the current value and
//! decrease/increase buttons) and `Counter` (a value cycled through
//! `s_counter_values` with buttons at both ends). Geometry is read from
//! the layout properties (`i_slider_hspace`, `i_button_width`,
//! `i_truck_vpos`, `i_dent_vpos`, the `sld_*_text` labels sit centred on
//! the track's ends) [I: the GUI classes' own draw code was not traced].
//!
//! Both act on a click, a press and a release on the same part [O class
//! wiring, I slot meaning]: the Counter's `but_dec` / `but_inc` are
//! Buttons with a CounterSubscriber (vftable 0x8ce234, its own slot 5
//! calls the handler) on 0x7b4270 / 0x7b3f50 (0x7b4390), which step one
//! value and at an end wrap when `cycled` or else stay; its value label
//! is not a button, so a click on it does nothing. The slider's buttons
//! and track have MouseClickSubscribers (0x7e6b00); the track's
//! (0x7e6540 → 0x7e5600) snaps to the nearest option of the click's x.
//! The truck's DragSubscriber (vftable 0x8d1590: 0x7e88f0 → 0x7e51a0 →
//! 0x7e4e20) puts the truck's left edge at the mouse while dragged, kept
//! to `slider_hspace` − truck/2 ..= width − `slider_hspace` − truck/2,
//! and its other slider slot (0x7e8910) is the track click 0x7e6540, so
//! the drop snaps to the option nearest the mouse [O; I which slot is the
//! drop]. Both only act while the slider is `active` (0x7e51a0, 0x7e6540).
//! [I] the port starts the drag on a press anywhere on the track, not
//! only on the truck; the result is the same, as the click snaps too.

use crate::gui::{Input, MouseButton, Window};
use crate::widget::{Component, Rect, Value};

/// Option values of a slider (`0;1;3;5;7;9;10;`), else `left_value` ..=
/// `right_value`.
pub fn slider_values(c: &Component) -> Vec<i32> {
    let v: Vec<i32> = c.props.str("option_values").split(';').filter_map(|s| s.trim().parse().ok()).collect();
    if !v.is_empty() {
        return v;
    }
    let (a, b) = (c.props.int("left_value"), c.props.int("right_value"));
    if b >= a && b - a <= 1000 { (a..=b).collect() } else { vec![a, b] }
}

/// The track: the client rectangle less `slider_hspace` on each side.
pub fn slider_track(c: &Component) -> Rect {
    let hs = c.props.int("slider_hspace").max(0);
    Rect { x: c.client.x + hs, y: c.client.y, w: (c.client.w - 2 * hs).max(1), h: c.client.h }
}

/// X of option `i` of `n` on the track.
pub fn slider_x(track: Rect, i: usize, n: usize) -> i32 {
    if n <= 1 {
        return track.x;
    }
    track.x + (track.w * i as i32) / (n as i32 - 1)
}

/// Counter values (`#uiAllUnits,#uiUnitsMouseover`).
pub fn counter_values(c: &Component) -> Vec<String> {
    c.props.str("counter_values").split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()
}

/// The decrease and increase buttons of a slider or counter: squares of
/// `button_width` (the height for a counter) at the client's ends.
pub fn control_buttons(c: &Component) -> (Rect, Rect) {
    let r = c.client;
    let bw = if c.kind.eq_ignore_ascii_case("Counter") { r.h } else { c.props.int("button_width").max(1) };
    (Rect { x: r.x, y: r.y, w: bw, h: r.h }, Rect { x: r.x + r.w - bw, y: r.y, w: bw, h: r.h })
}

fn visible_controls<'a>(c: &'a Component, out: &mut Vec<&'a Component>) {
    if !c.visible() {
        return;
    }
    let k = c.kind.to_ascii_uppercase();
    if k == "OPTIONSSLIDER" || k == "COUNTER" {
        out.push(c);
    }
    for ch in &c.children {
        visible_controls(ch, out);
    }
}

/// The part of a slider or counter at (x, y): -1 the decrease button, 1
/// the increase button, 0 the slider's track; None for a counter's label.
fn part_at(c: &Component, x: i32, y: i32) -> Option<i32> {
    let (dec, inc) = control_buttons(c);
    if dec.contains(x, y) {
        Some(-1)
    } else if inc.contains(x, y) {
        Some(1)
    } else if c.kind.eq_ignore_ascii_case("Counter") || !c.client.contains(x, y) {
        None
    } else {
        Some(0)
    }
}

impl Window {
    /// Route a mouse event to the sliders and counters (they are
    /// `transparent` in the layouts, so the ordinary hit test passes over
    /// them). A left press records the part under the mouse; the release
    /// on the same part acts and returns the control's name: a track click
    /// snaps to the nearest option, the buttons step one option (a counter
    /// wraps when `cycled`). A move while the track is held drags the
    /// slider's truck; its release, wherever it is, snaps to the option
    /// nearest the mouse.
    pub fn control_input(&mut self, input: Input) -> Option<String> {
        match input {
            Input::Down { x, y, button: MouseButton::Left } => {
                let mut found = Vec::new();
                visible_controls(&self.root, &mut found);
                let hit = found.into_iter().rev().find(|c| c.active() && c.client.contains(x, y));
                self.input.control_press = hit.and_then(|c| part_at(c, x, y).map(|p| (c.name.clone(), p)));
                self.input.control_drag = None;
                None
            }
            Input::Move { x, .. } => {
                if self.input.control_press.as_ref().is_some_and(|(_, p)| *p == 0) {
                    self.input.control_drag = Some(x);
                }
                None
            }
            Input::Up { x, y, button: MouseButton::Left } => {
                let (name, part) = self.input.control_press.take()?;
                let dragged = self.input.control_drag.take().is_some();
                let c = self.root.find(&name)?;
                if !(c.visible() && c.active()) || (part_at(c, x, y) != Some(part) && !dragged) {
                    return None;
                }
                self.adjust_control(&name, part, x)
            }
            _ => None,
        }
    }

    /// Step control `name` by `part` (see [`Window::control_input`]).
    fn adjust_control(&mut self, name: &str, part: i32, x: i32) -> Option<String> {
        let name = name.to_owned();
        let c = self.root.find_mut(&name)?;
        if c.kind.eq_ignore_ascii_case("Counter") {
            let vals = counter_values(c);
            if vals.is_empty() {
                return None;
            }
            let cur = c.props.str("value");
            let i = vals.iter().position(|v| v.eq_ignore_ascii_case(&cur)).unwrap_or(0) as i32;
            let n = vals.len() as i32;
            let cycled = c.props.bool_or("cycled", true);
            let mut j = i + part;
            if cycled {
                j = j.rem_euclid(n);
            } else {
                j = j.clamp(0, n - 1);
            }
            c.props.set("value", Value::Str(vals[j as usize].clone()));
            return Some(name);
        }
        let vals = slider_values(c);
        if vals.is_empty() {
            return None;
        }
        let cur = c.props.int("value");
        let i = vals.iter().enumerate().min_by_key(|(_, v)| (**v - cur).abs()).map_or(0, |(i, _)| i);
        let j = if part < 0 {
            i.saturating_sub(1)
        } else if part > 0 {
            (i + 1).min(vals.len() - 1)
        } else {
            let t = slider_track(c);
            // Halfway between two options goes to the upper (0x7e5600).
            (0..vals.len()).rev().min_by_key(|&k| (slider_x(t, k, vals.len()) - x).abs()).unwrap_or(i)
        };
        c.props.set("value", Value::Int(vals[j]));
        Some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slider() -> Component {
        let mut c = Component::new("OptionsSlider");
        c.name = "s".into();
        c.props.set("option_values", Value::Str("0;1;3;5;7;9;10;".into()));
        c.props.set("slider_hspace", Value::Int(40));
        c.props.set("button_width", Value::Int(20));
        c.props.set("value", Value::Int(5));
        c.client = Rect { x: 102, y: 470, w: 400, h: 20 };
        c
    }

    #[test]
    fn slider_snaps_and_steps() {
        let c = slider();
        assert_eq!(slider_values(&c), vec![0, 1, 3, 5, 7, 9, 10]);
        let t = slider_track(&c);
        // The sld_*_text labels (40 wide at 122 and 442) centre on the ends.
        assert_eq!((t.x, t.x + t.w), (142, 462));
        let mut root = Component::new("Panel");
        root.client = Rect { x: 0, y: 0, w: 1024, h: 768 };
        root.children.push(c);
        let mut w = Window { name: "T".into(), path: String::new(), root, report: Default::default(), input: Default::default() };
        assert_eq!(click(&mut w, 110, 480).as_deref(), Some("s"));
        assert_eq!(w.root.find("s").unwrap().props.int("value"), 3);
        click(&mut w, 495, 480);
        assert_eq!(w.root.find("s").unwrap().props.int("value"), 5);
        click(&mut w, 462, 480);
        assert_eq!(w.root.find("s").unwrap().props.int("value"), 10);
        assert_eq!(click(&mut w, 10, 10), None);
        // A press on the decrease button released elsewhere does nothing.
        w.control_input(Input::Down { x: 110, y: 480, button: MouseButton::Left });
        assert_eq!(w.control_input(Input::Up { x: 300, y: 480, button: MouseButton::Left }), None);
        assert_eq!(w.root.find("s").unwrap().props.int("value"), 10);
        // The truck dragged off the slider drops on the nearest option.
        w.control_input(Input::Down { x: 300, y: 480, button: MouseButton::Left });
        w.control_input(Input::Move { x: 150, y: 520 });
        assert_eq!(w.input.control_drag, Some(150));
        assert_eq!(w.control_input(Input::Up { x: 150, y: 520, button: MouseButton::Left }).as_deref(), Some("s"));
        assert_eq!(w.root.find("s").unwrap().props.int("value"), 0);
        assert_eq!(w.input.control_drag, None);
        // An inactive slider takes nothing.
        w.root.find_mut("s").unwrap().props.set("active", Value::Bool(false));
        assert_eq!(click(&mut w, 462, 480), None);
        assert_eq!(w.root.find("s").unwrap().props.int("value"), 0);
    }

    fn click(w: &mut Window, x: i32, y: i32) -> Option<String> {
        assert_eq!(w.control_input(Input::Down { x, y, button: MouseButton::Left }), None);
        w.control_input(Input::Up { x, y, button: MouseButton::Left })
    }

    #[test]
    fn a_counter_steps_on_its_buttons_only() {
        let mut c = Component::new("Counter");
        c.name = "c".into();
        c.props.set("counter_values", Value::Str("a,b,c".into()));
        c.props.set("value", Value::Str("a".into()));
        c.props.set("cycled", Value::Bool(false));
        c.client = Rect { x: 100, y: 100, w: 410, h: 20 };
        let mut root = Component::new("Panel");
        root.client = Rect { x: 0, y: 0, w: 1024, h: 768 };
        root.children.push(c);
        let mut w = Window { name: "T".into(), path: String::new(), root, report: Default::default(), input: Default::default() };
        let v = |w: &Window| w.root.find("c").unwrap().props.str("value");
        assert_eq!(click(&mut w, 300, 110), None);
        assert_eq!(v(&w), "a");
        click(&mut w, 105, 110);
        assert_eq!(v(&w), "a");
        click(&mut w, 505, 110);
        click(&mut w, 505, 110);
        click(&mut w, 505, 110);
        assert_eq!(v(&w), "c");
        w.root.find_mut("c").unwrap().props.set("cycled", Value::Bool(true));
        click(&mut w, 505, 110);
        assert_eq!(v(&w), "a");
        click(&mut w, 105, 110);
        assert_eq!(v(&w), "c");
    }
}
