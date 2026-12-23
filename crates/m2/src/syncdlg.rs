//! The sync-restore question after a desync (GameStateConfirmSyncRestore,
//! ConfirmSyncRestoreDialog).
//!
//! The original [O]: the host's restore message (Multiplayer.dll 0x10009220,
//! sent when a client's state check 0x10009730 differs) takes every machine
//! out of the level (Level_Net → UnloadLevel → ConfirmSyncRestore on
//! `evRestoreSync` 0x6ad068, state tree 0x40afe0). The dialog (0x7276f0, in
//! SYSTEM_MSG, title `#sg01_GenericName`):
//! * the host: `#uiSyncContinueMessage` with Yes and No; Yes reads
//!   `#uiStdYes (N)` counting down 15 s and is chosen when the time is up
//!   ("Autoselection: Yes", 0x726e20); the answer goes to the server
//!   (ReplyToServer 0x26, 1 or 0);
//! * a client: `#uiSyncWaitingMessage` with `#uiStdCancel (N)` counting
//!   down 60 s, active while more than 15 s remain; at 0 it leaves
//!   (ConfirmSyncRestoreClientCancel).
//!
//! The server's answer (MT_SYNCREQUIRED, 0x1000ee80 → 0x6c568f, handled at
//! 0x727460): needSync 1 starts the game again from the host's state
//! (StartMultiplayerGame); 0 sends a client to the main menu with
//! `#uiServerDisconnect` and the host back.
//!
//! The port keeps the level on screen under the dialog [I] and restores in
//! place (lockstep SYNCWAIT / RESTORE / RESTORED).

use m2_ui::{DrawList, Gui, Input, UiEvent, Value, Window};
use m2_vfs::Vfs;

/// The host's time to answer (0x7276f0: 60 − 45 for the host).
pub const HOST_SECONDS: f32 = 15.0;
/// A client's wait for the host.
pub const CLIENT_SECONDS: f32 = 60.0;
/// A client's Cancel is active while more than this remains (+0x20).
pub const CANCEL_AFTER: f32 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SyncAct {
    None,
    /// Host: restore everyone from my state.
    Yes,
    /// Host: end the game.
    No,
    /// Client: stop waiting and leave.
    Cancel,
}

pub struct SyncDlg {
    pub host: bool,
    pub win: Window,
    /// Seconds left.
    pub left: f32,
    shown: i32,
    /// `#uiStdYes` / `#uiStdCancel`, resolved.
    button: String,
}

fn set(win: &mut Window, name: &str, prop: &str, v: Value) {
    if let Some(c) = win.root.find_mut(name) {
        c.props.set(prop, v);
    }
}

impl SyncDlg {
    pub fn new(gui: &Gui, vfs: &Vfs, host: bool, size: (i32, i32)) -> Option<SyncDlg> {
        let mut win = match gui.window(vfs, "SYSTEM_MSG") {
            Ok(w) => w,
            Err(e) => {
                eprintln!("SYSTEM_MSG: {e:#}");
                return None;
            }
        };
        let text = if host { "#uiSyncContinueMessage" } else { "#uiSyncWaitingMessage" };
        set(&mut win, "win_title_text", "caption", Value::Str(gui.loc.resolve("#sg01_GenericName").to_owned()));
        set(&mut win, "win_text", "caption", Value::Str(gui.loc.resolve(text).to_owned()));
        set(&mut win, "win_text", "word_wrap", Value::Bool(true));
        for (n, v) in [("but_yes", host), ("but_not", host), ("but_ok", !host)] {
            win.set_var(&format!("{n}_visible"), Value::Bool(v));
            set(&mut win, n, "visible", Value::Bool(v));
        }
        win.layout(size.0, size.1);
        let button = gui.loc.resolve(if host { "#uiStdYes" } else { "#uiStdCancel" }).to_owned();
        let mut d = SyncDlg { host, win, left: if host { HOST_SECONDS } else { CLIENT_SECONDS }, shown: -1, button };
        d.label();
        Some(d)
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        self.win.layout(w, h);
    }

    /// The count on the button (`#uiStdYes (N)` / `#uiStdCancel (N)`).
    fn label(&mut self) {
        let n = self.left.ceil().max(0.0) as i32;
        if n == self.shown {
            return;
        }
        self.shown = n;
        let name = if self.host { "but_yes" } else { "but_ok" };
        let text = format!("{} ({n})", self.button);
        set(&mut self.win, name, "text", Value::Str(text));
        if !self.host {
            set(&mut self.win, "but_ok", "active", Value::Bool(self.left > CANCEL_AFTER));
        }
    }

    /// Time passes; at 0 the host's answer is Yes and a client leaves.
    pub fn tick(&mut self, dt: f32) -> SyncAct {
        self.left -= dt;
        if self.left <= 0.0 {
            return if self.host { SyncAct::Yes } else { SyncAct::Cancel };
        }
        self.label();
        SyncAct::None
    }

    /// A click on Yes, No or Cancel.
    pub fn input(&mut self, input: Input) -> SyncAct {
        for e in self.win.handle(input) {
            let UiEvent::Message { action: Some(a), message, .. } = e else { continue };
            if !message.eq_ignore_ascii_case("MT_MOUSELCLICK") {
                continue;
            }
            match a.as_str() {
                "_SysMsg_Yes" if self.host => return SyncAct::Yes,
                "_SysMsg_No" if self.host => return SyncAct::No,
                "_SysMsg_OK" if !self.host && self.left > CANCEL_AFTER => return SyncAct::Cancel,
                _ => {}
            }
        }
        SyncAct::None
    }

    pub fn draw(&self, gui: &mut Gui, vfs: &Vfs, size: (i32, i32)) -> DrawList {
        gui.draw(vfs, &self.win, size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_sync_dialog_counts_down() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let gui = Gui::load(&vfs).unwrap();
        for key in ["#uiSyncContinueMessage", "#uiSyncWaitingMessage", "#uiStdYes", "#uiStdCancel"] {
            assert_ne!(gui.loc.resolve(key), key, "{key} is localized");
        }
        let mut h = SyncDlg::new(&gui, &vfs, true, (1280, 720)).unwrap();
        let text = |d: &SyncDlg, n: &str| d.win.root.find(n).map(|c| c.props.str("text")).unwrap_or_default();
        assert!(text(&h, "but_yes").ends_with("(15)"), "{}", text(&h, "but_yes"));
        assert_eq!(h.tick(5.2), SyncAct::None);
        assert!(text(&h, "but_yes").ends_with("(10)"));
        assert_eq!(h.tick(10.0), SyncAct::Yes, "Autoselection: Yes");
        let mut c = SyncDlg::new(&gui, &vfs, false, (1280, 720)).unwrap();
        assert!(text(&c, "but_ok").ends_with("(60)"));
        assert_eq!(c.tick(50.0), SyncAct::None);
        assert_eq!(c.win.root.find("but_ok").map(|b| b.props.bool("active")), Some(false), "Cancel is off in the last 15 s");
        assert_eq!(c.tick(10.5), SyncAct::Cancel);
    }
}
