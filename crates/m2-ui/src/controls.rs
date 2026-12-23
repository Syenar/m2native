//! The options window's value controls: `OptionsSlider` (a track with
//! dents at its `s_option_values`, a truck on the current value and
//! decrease/increase buttons) and `Counter` (a value cycled through
//! `s_counter_values` with buttons at both ends). Geometry is read from
//! the layout properties (`i_slider_hspace`, `i_button_width`,
//! `i_truck_vpos`, `i_dent_vpos`, the `sld_*_text` labels sit centred on
//! the track's ends) [I: the GUI classes' own draw code was not traced].

use crate::gui::Window;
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

impl Window {
    /// A click on a slider or counter (they are `transparent` in the
    /// layouts, so the ordinary hit test passes over them): step it and
    /// return its name. A press on a slider's track snaps to the nearest
    /// option; the buttons step one option (a counter cycles when
    /// `b_cycled`).
    pub fn adjust_control(&mut self, x: i32, y: i32) -> Option<String> {
        let mut found = Vec::new();
        visible_controls(&self.root, &mut found);
        let hit = found.into_iter().rev().find(|c| c.active() && c.client.contains(x, y))?;
        let name = hit.name.clone();
        let (dec, inc) = control_buttons(hit);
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
            let step = if dec.contains(x, y) { -1 } else if inc.contains(x, y) { 1 } else { 1 };
            let mut j = i + step;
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
        let j = if dec.contains(x, y) {
            i.saturating_sub(1)
        } else if inc.contains(x, y) {
            (i + 1).min(vals.len() - 1)
        } else {
            let t = slider_track(c);
            (0..vals.len()).min_by_key(|&k| (slider_x(t, k, vals.len()) - x).abs()).unwrap_or(i)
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
        assert_eq!(w.adjust_control(110, 480).as_deref(), Some("s"));
        assert_eq!(w.root.find("s").unwrap().props.int("value"), 3);
        w.adjust_control(495, 480);
        assert_eq!(w.root.find("s").unwrap().props.int("value"), 5);
        w.adjust_control(462, 480);
        assert_eq!(w.root.find("s").unwrap().props.int("value"), 10);
        assert_eq!(w.adjust_control(10, 10), None);
    }
}
