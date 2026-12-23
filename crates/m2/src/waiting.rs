//! The "waiting for players" window of a multiplayer game
//! (`INTERNET_WAITING` in GAME_WINDOW; WaitingPlayersWindow, OnOpen
//! 0x5e4640, fill 0x5e3d10, update 0x5e48a0, show 0x5e3b60, hide 0x5e3c40,
//! OnKickWaitPlayer 0x5e4c40) [O].
//!
//! * Shown or hidden at most once in 3 s (0x5e48a0: `FromSecond(3.0)` at
//!   0x897ba8) [O]. The port asks for it when the host has waited
//!   [`STALL_SECS`] for a player's input [I: the original's request comes
//!   from its network layer].
//! * A row (`TMP_LIST_FRACTION1..3`) per player waited for: name, place
//!   colour, the progress bar for the host only (0x5e3d10:
//!   `progress_vis` = MySessionClientID() == 0), no kick button yet.
//! * On the host the bar fills by `seconds * 1e6 / 150000` (0x8a3cf8,
//!   0x8a3cfc), 100 in 15 s, the text the seconds left,
//!   `(int)(15 - p * 0.15 + 0.5)` (0x8a3ce0, 0x8a3a5c; "%i" 0x8a3cdc); at
//!   99.99 (0x8a3ce4) the text goes and `but_kick_player` shows [O; REA
//!   read_bytes ev_6c002285..., ev_c346286c..., ev_35e9979c...].
//! * The kick button (KickWaitPlayer, bound in code: the layout names no
//!   action) disconnects the player (Game::Multiplayer::DisconnectClient)
//!   and refills the list [O].

use m2_ui::{Value, Window};

/// Seconds of waiting for a player before the window is asked for [I].
pub const STALL_SECS: f32 = 1.0;
/// Show/hide at most this often (0x897ba8 = 3.0).
pub const TOGGLE_SECS: f32 = 3.0;
/// Progress per second: 1e6 / 150000 (100 in 15 s).
pub const RATE: f32 = 1.0e6 / 150_000.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub slot: u8,
    pub name: String,
    pub color: u32,
    pub progress: f32,
}

#[derive(Debug, Default)]
pub struct Waiting {
    pub shown: bool,
    pub rows: Vec<Row>,
    host: bool,
    stalled: f32,
    since_toggle: Option<f32>,
    /// Slots the host chose to kick.
    pub kicks: Vec<u8>,
    dirty: bool,
}

impl Waiting {
    /// A frame: `ticked` the game ran a tick, `waited` the players it
    /// waits for (slot, name, colour).
    pub fn update(&mut self, dt: f32, ticked: bool, waited: Vec<(u8, String, u32)>, host: bool) {
        self.host = host;
        if let Some(t) = &mut self.since_toggle {
            *t += dt;
        }
        self.stalled = if ticked { 0.0 } else { self.stalled + dt };
        let was = self.shown;
        let want = self.stalled >= STALL_SECS && !waited.is_empty();
        if want != self.shown && self.since_toggle.is_none_or(|t| t > TOGGLE_SECS) {
            self.shown = want;
            self.since_toggle = Some(0.0);
            self.dirty = true;
        }
        // The rows follow the players waited for; a new one starts at 0.
        let old = std::mem::take(&mut self.rows);
        for (slot, name, color) in waited {
            let progress = old.iter().find(|r| r.slot == slot).map_or(0.0, |r| r.progress);
            self.rows.push(Row { slot, name, color, progress });
        }
        if self.rows.len() != old.len() || self.rows.iter().zip(&old).any(|(a, b)| a.slot != b.slot) {
            self.dirty = true;
        }
        // The clock starts at the first update shown (0x5e48a0 +0x20).
        if was && self.shown && host {
            for r in &mut self.rows {
                r.progress = (r.progress + dt * RATE).clamp(0.0, 100.0);
            }
            self.dirty = true;
        }
    }

    /// The host's kick may be pressed for this row.
    pub fn kickable(&self, r: &Row) -> bool {
        self.host && r.progress >= 99.99
    }

    /// The text over a row's bar: seconds left, nothing once full.
    pub fn text(r: &Row) -> String {
        if r.progress >= 99.99 {
            String::new()
        } else {
            ((15.0 - r.progress * 0.15 + 0.5) as i32).to_string()
        }
    }

    /// The row whose kick button is at (x, y).
    pub fn kick_at(&self, win: &Window, x: i32, y: i32) -> Option<usize> {
        if !self.shown {
            return None;
        }
        let w = win.root.find("INTERNET_WAITING")?;
        (0..self.rows.len()).find(|&i| {
            w.find(&format!("TMP_LIST_FRACTION{}", i + 1))
                .and_then(|t| t.find("but_kick_player"))
                .is_some_and(|b| b.visible() && b.client.contains(x, y))
                && self.kickable(&self.rows[i])
        })
    }

    /// KickWaitPlayer on a row.
    pub fn kick(&mut self, row: usize) {
        if let Some(r) = self.rows.get(row) {
            if self.kickable(r) {
                self.kicks.push(r.slot);
            }
        }
    }

    pub fn fill(&mut self, win: &mut Window) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let Some(w) = win.root.find_mut("INTERNET_WAITING") else { return };
        w.props.set("visible", Value::Bool(self.shown));
        for i in 0..4 {
            let Some(t) = w.find_mut(&format!("TMP_LIST_FRACTION{}", i + 1)) else { continue };
            let Some(r) = self.rows.get(i) else {
                t.props.set("visible", Value::Bool(false));
                continue;
            };
            t.props.set("visible", Value::Bool(true));
            t.set_var("player_name", Value::Str(r.name.clone()));
            t.set_var("fraction_color", Value::Str(format!("0x{:08X}", r.color)));
            // No place number (FUN_00751e50: an empty string); the race
            // panel hidden (0x5e3d10 shows it only with races, 0x5eadd0).
            if let Some(b) = t.find_mut("BUT_fracselect") {
                b.props.set("text", Value::Str(String::new()));
            }
            t.set_var("panel_kingdom_vis", Value::Bool(false));
            t.set_var("PANEL_player_selection_vis", Value::Bool(false));
            t.set_var("progress_vis", Value::Bool(self.host));
            t.set_var("progress_value", Value::Int(r.progress as i32));
            t.set_var("progress_text", Value::Str(Self::text(r)));
            let k = r.progress >= 99.99 && self.host;
            t.set_var("but_kick_player_visible", Value::Bool(k));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_window_counts_down_to_the_kick() {
        let mut w = Waiting::default();
        let p = || vec![(2u8, "Bob".to_owned(), 0xff00ff00)];
        w.update(0.5, false, p(), true);
        assert!(!w.shown, "a short wait shows nothing");
        w.update(0.6, false, p(), true);
        assert!(w.shown);
        assert_eq!(Waiting::text(&w.rows[0]), "15");
        for _ in 0..140 {
            w.update(0.1, false, p(), true);
        }
        assert!(!w.kickable(&w.rows[0]), "{}", w.rows[0].progress);
        assert_eq!(Waiting::text(&w.rows[0]), "1");
        w.update(1.0, false, p(), true);
        assert!(w.kickable(&w.rows[0]));
        assert_eq!(Waiting::text(&w.rows[0]), "");
        w.kick(0);
        assert_eq!(w.kicks, vec![2]);
        // The player's input comes: hidden again, not before 3 s.
        w.update(0.1, true, vec![], true);
        assert!(!w.shown);
        // A client sees the window without bar or kick.
        let mut c = Waiting::default();
        c.update(1.5, false, p(), false);
        assert!(c.shown);
        for _ in 0..200 {
            c.update(0.1, false, p(), false);
        }
        assert!(!c.kickable(&c.rows[0]));
    }
}
