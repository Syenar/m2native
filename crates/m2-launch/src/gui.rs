//! The graphical launcher (`m2launch gui`): choose the Majesty 2 folder and
//! edition, check for and install updates, and start the game.
//!
//! An egui interface in a winit window, painted on the CPU ([`crate::raster`])
//! into a softbuffer surface, so it opens where the game's GPU renderer might
//! not. The state and actions are [`crate::panel::Panel`]'s.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use crate::http::HttpFetch;
use crate::locate::SearchEnv;
use crate::panel::{Panel, UpdateState};
use crate::raster::{self, Textures};
use crate::{update, TARGET, VERSION};

/// What a background job reports.
enum Done {
    Checked(Box<Result<update::Selection>>, String, bool),
    Applied(Result<String>),
    /// An `m2native://` link the system sent (macOS: the Get URL event).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Link(String),
}

struct Win {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    _context: softbuffer::Context<Rc<Window>>,
    state: egui_winit::State,
}

struct App {
    panel: Panel,
    env: SearchEnv,
    ctx: egui::Context,
    win: Option<Win>,
    textures: Textures,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    /// The folder typed in the path box.
    typed: String,
    /// When egui next wants a frame without input.
    repaint_at: Option<Instant>,
    /// The game program to start once the window is gone.
    start: Option<PathBuf>,
    error: Option<anyhow::Error>,
}

/// Open the launcher window; returns when it closes, after starting the game
/// if the player chose Play.
pub fn run() -> Result<()> {
    let env = SearchEnv::from_process();
    let panel = Panel::load(&env);
    let (tx, rx) = channel();
    let typed = panel.game().map(|g| g.display().to_string()).unwrap_or_default();
    let mut app = App { panel, env, ctx: egui::Context::default(), win: None, textures: Textures::default(), tx, rx, typed, repaint_at: None, start: None, error: None };
    if app.panel.cfg.update() {
        app.check();
    }
    let event_loop = EventLoop::new().context("no window system (try the m2launch commands in a terminal)")?;
    // The NSApplication exists now and has not finished launching: the link
    // that started the app arrives after this (crate::macurl).
    #[cfg(target_os = "macos")]
    {
        let tx = std::sync::Mutex::new(app.tx.clone());
        let proxy = event_loop.create_proxy();
        crate::macurl::install(move |url| {
            if let Ok(tx) = tx.lock() {
                let _ = tx.send(Done::Link(url));
            }
            let _ = proxy.send_event(());
        });
    }
    event_loop.run_app(&mut app)?;
    if let Some(e) = app.error {
        return Err(e);
    }
    if let Some(game) = app.start {
        let mut cmd = std::process::Command::new(&game);
        if let Some(d) = game.parent() {
            cmd.current_dir(d);
        }
        cmd.spawn().with_context(|| format!("starting {}", game.display()))?;
    }
    Ok(())
}

impl App {
    fn check(&mut self) {
        let dir = update::install_dir();
        let current = update::current_version(dir.as_deref(), TARGET);
        let release_install = dir.as_deref().is_some_and(|d| update::installed_version(d, TARGET).is_some());
        let pre = self.panel.cfg.prerelease();
        self.panel.update = UpdateState::Checking;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = update::check_with(&HttpFetch, &current, pre, TARGET);
            let _ = tx.send(Done::Checked(Box::new(r), current.to_string(), release_install));
        });
    }

    fn install(&mut self, rel: update::Release) {
        let Some(dir) = update::install_dir() else {
            self.panel.update = UpdateState::Failed("cannot find the folder of m2launch".into());
            return;
        };
        self.panel.update = UpdateState::Installing(format!("Downloading {}...", rel.asset));
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let current = update::current_version(Some(&dir), TARGET);
            let r = update::apply(&HttpFetch, &rel, &dir);
            match &r {
                Ok(v) => update::write_status(&dir, &format!("updated m2native {current} to {v}")),
                Err(e) => update::write_status(&dir, &format!("update to {} failed: {e:#}", rel.tag)),
            }
            let _ = tx.send(Done::Applied(r));
        });
    }

    /// Take finished jobs; true when there were any.
    fn jobs(&mut self) -> bool {
        let mut any = false;
        while let Ok(d) = self.rx.try_recv() {
            any = true;
            match d {
                Done::Checked(r, current, release_install) => self.panel.checked(*r, &current, release_install),
                Done::Applied(r) => self.panel.applied(r),
                Done::Link(url) => {
                    self.panel.message = Some(match crate::links::open_link(&url) {
                        Ok(m) => m,
                        Err(e) => format!("{e:#}"),
                    })
                }
            }
        }
        any
    }

    fn redraw(&mut self, el: &ActiveEventLoop) {
        let Some(win) = &mut self.win else { return };
        let raw = win.state.take_egui_input(&win.window);
        let mut acts = Vec::new();
        let panel = &self.panel;
        let typed = &mut self.typed;
        let out = self.ctx.run_ui(raw, |ui| ui_panel(ui, panel, typed, &mut acts));
        win.state.handle_platform_output(&win.window, out.platform_output);
        self.textures.set(&out.textures_delta);
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        let size = win.window.inner_size();
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            if win.surface.resize(w, h).is_ok() {
                if let Ok(mut buf) = win.surface.buffer_mut() {
                    let bg = self.ctx.global_style().visuals.panel_fill;
                    raster::paint(&mut buf, size.width as usize, size.height as usize, [bg.r(), bg.g(), bg.b()], &prims, out.pixels_per_point, &self.textures);
                    let _ = buf.present();
                }
            }
        }
        self.textures.free(out.textures_delta);
        self.repaint_at = out.viewport_output.get(&egui::ViewportId::ROOT).and_then(|v| Instant::now().checked_add(v.repaint_delay));
        for a in acts {
            self.act(a, el);
        }
    }

    fn act(&mut self, a: Act, el: &ActiveEventLoop) {
        match a {
            Act::Choose(p) => {
                if self.panel.choose(&p).is_ok() {
                    self.typed = p.display().to_string();
                }
            }
            Act::Browse => match pick_folder(self.panel.game().as_deref()) {
                Ok(Some(p)) => {
                    if self.panel.choose(&p).is_ok() {
                        self.typed = p.display().to_string();
                    }
                }
                Ok(None) => {}
                Err(e) => self.panel.message = Some(e),
            },
            Act::Search => self.panel.search(&self.env),
            Act::Expansion(n) => {
                let _ = self.panel.set_expansion(n);
            }
            Act::Check => self.check(),
            Act::Install(rel) => self.install(rel),
            Act::Play => match self.panel.play() {
                Ok(game) => {
                    self.start = Some(game);
                    el.exit();
                }
                Err(e) => self.panel.message = Some(e),
            },
        }
        if let Some(w) = &self.win {
            w.window.request_redraw();
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(format!("m2native {VERSION}"))
            .with_inner_size(LogicalSize::new(600.0, 480.0))
            .with_min_inner_size(LogicalSize::new(420.0, 360.0));
        let made = (|| -> Result<Win> {
            let window = Rc::new(el.create_window(attrs)?);
            let context = softbuffer::Context::new(window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
            let surface = softbuffer::Surface::new(&context, window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
            let state = egui_winit::State::new(self.ctx.clone(), egui::ViewportId::ROOT, &window, Some(window.scale_factor() as f32), window.theme(), Some(4096));
            Ok(Win { window, surface, _context: context, state })
        })();
        match made {
            Ok(w) => {
                w.window.request_redraw();
                self.win = Some(w);
            }
            Err(e) => {
                self.error = Some(e.context("cannot open the launcher window"));
                el.exit();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(win) = &mut self.win else { return };
        let resp = win.state.on_window_event(&win.window, &event);
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested => self.redraw(el),
            _ => {
                if resp.repaint {
                    win.window.request_redraw();
                }
            }
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.jobs() {
            if let Some(w) = &self.win {
                w.window.request_redraw();
            }
        }
        let now = Instant::now();
        if self.repaint_at.is_some_and(|t| t <= now) {
            self.repaint_at = None;
            if let Some(w) = &self.win {
                w.window.request_redraw();
            }
        }
        // A running job is looked at every 100 ms.
        let poll = self.panel.update.busy().then(|| now + Duration::from_millis(100));
        match [self.repaint_at, poll].into_iter().flatten().min() {
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}

/// What a frame's clicks asked for.
enum Act {
    Choose(PathBuf),
    Browse,
    Search,
    Expansion(u8),
    Check,
    Install(update::Release),
    Play,
}

fn edition_name(n: u8) -> String {
    match n {
        0 => "Majesty 2".to_string(),
        n => format!("Expansion {n}"),
    }
}

fn ui_panel(ui: &mut egui::Ui, p: &Panel, typed: &mut String, acts: &mut Vec<Act>) {
    egui::Frame::new().inner_margin(16.0).show(ui, |ui| {
        ui.heading(format!("m2native {VERSION}"));
        ui.add_space(8.0);

        ui.strong("Majesty 2 folder");
        match (p.game(), p.report()) {
            (Some(g), Some(r)) => {
                ui.label(g.display().to_string());
                ui.weak(format!("{}{}", r.summary(), if p.configured() { "" } else { " (found, not chosen yet)" }));
                for problem in &r.problems {
                    ui.colored_label(ui.visuals().warn_fg_color, problem);
                }
            }
            _ => {
                ui.colored_label(ui.visuals().warn_fg_color, "No Majesty 2 install found. Choose the folder that holds Majesty2.exe.");
            }
        }
        if p.installs.len() > 1 {
            egui::ComboBox::from_id_salt("installs").selected_text("Installs found").width(ui.available_width().min(520.0)).show_ui(ui, |ui| {
                for i in &p.installs {
                    let used = p.game().as_deref() == Some(i.path.as_path());
                    if ui.selectable_label(used, format!("{} ({})", i.path.display(), i.sources_text())).clicked() && !used {
                        acts.push(Act::Choose(i.path.clone()));
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            let field = ui.add(egui::TextEdit::singleline(typed).hint_text("Folder with Majesty2.exe").desired_width((ui.available_width() - 210.0).max(120.0)));
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Use").clicked() || enter) && !typed.trim().is_empty() {
                acts.push(Act::Choose(PathBuf::from(typed.trim().trim_matches('"'))));
            }
            if ui.button("Browse...").clicked() {
                acts.push(Act::Browse);
            }
            if ui.button("Search").clicked() {
                acts.push(Act::Search);
            }
        });

        let editions = p.editions();
        if editions.len() > 1 {
            ui.add_space(8.0);
            ui.strong("Edition");
            ui.horizontal_wrapped(|ui| {
                let cur = p.cfg.expansion();
                for n in editions {
                    if ui.radio(cur == n, edition_name(n)).clicked() && cur != n {
                        acts.push(Act::Expansion(n));
                    }
                }
            });
        }

        ui.add_space(8.0);
        ui.strong("Updates");
        ui.horizontal_wrapped(|ui| match &p.update {
            UpdateState::Idle => {
                if ui.button("Check for updates").clicked() {
                    acts.push(Act::Check);
                }
            }
            UpdateState::Checking => {
                ui.spinner();
                ui.label("Asking GitHub for releases...");
            }
            UpdateState::Installing(what) => {
                ui.spinner();
                ui.label(what);
            }
            UpdateState::UpToDate(s) | UpdateState::Installed(s) => {
                ui.label(s);
                if ui.small_button("Check again").clicked() {
                    acts.push(Act::Check);
                }
            }
            UpdateState::Failed(e) => {
                ui.colored_label(ui.visuals().error_fg_color, e);
                if ui.small_button("Try again").clicked() {
                    acts.push(Act::Check);
                }
            }
            UpdateState::Available { release, installable } => {
                let kind = if release.prerelease { "pre-release" } else { "release" };
                ui.label(format!("m2native {} is available ({kind} {}).", release.version, release.tag));
                if *installable {
                    if ui.button("Install").clicked() {
                        acts.push(Act::Install(release.clone()));
                    }
                } else {
                    ui.weak(format!("This copy is not a release install; download {} from the release page.", release.asset));
                }
            }
        });

        ui.add_space(16.0);
        ui.separator();
        let play = p.play();
        ui.horizontal(|ui| {
            let b = ui.add_enabled(play.is_ok(), egui::Button::new(egui::RichText::new("Play").size(20.0)).min_size(egui::vec2(120.0, 36.0)));
            if b.clicked() {
                acts.push(Act::Play);
            }
            if let Err(why) = &play {
                ui.weak(why);
            }
        });
        if let Some(m) = &p.message {
            ui.add_space(6.0);
            ui.label(m);
        }
        ui.add_space(4.0);
        ui.weak(match p.cfg.path() {
            Some(s) => format!("Settings: {}", s.display()),
            None => "Settings: no location (no home folder?)".to_string(),
        });
    });
}

/// The system's folder picker; Ok(None) when cancelled.
#[cfg(any(windows, target_os = "macos"))]
fn pick_folder(start: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let mut d = rfd::FileDialog::new().set_title("The Majesty 2 folder (with Majesty2.exe)");
    if let Some(s) = start {
        d = d.set_directory(s);
    }
    Ok(d.pick_folder())
}

/// zenity or kdialog where there is one; else the path box.
#[cfg(not(any(windows, target_os = "macos")))]
fn pick_folder(start: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let start = start.map(|s| s.display().to_string()).unwrap_or_default();
    let title = "The Majesty 2 folder (with Majesty2.exe)";
    let tries: [(&str, Vec<String>); 2] = [
        ("zenity", vec!["--file-selection".into(), "--directory".into(), format!("--title={title}"), format!("--filename={start}/")]),
        ("kdialog", vec!["--getexistingdirectory".into(), start.clone(), "--title".into(), title.into()]),
    ];
    for (prog, args) in tries {
        match std::process::Command::new(prog).args(&args).output() {
            Ok(o) if o.status.success() => {
                let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                return Ok((!s.is_empty()).then(|| PathBuf::from(s)));
            }
            // Cancelled.
            Ok(_) => return Ok(None),
            Err(_) => continue,
        }
    }
    Err("No folder picker (zenity or kdialog) here: type the folder in the box and press Use.".into())
}

/// One frame of the panel at `size` points, painted off-screen.
#[cfg(test)]
fn frame(p: &Panel, size: (usize, usize)) -> Vec<u32> {
    let ctx = egui::Context::default();
    let mut textures = Textures::default();
    let input = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size.0 as f32, size.1 as f32))), ..Default::default() };
    let mut typed = p.game().map(|g| g.display().to_string()).unwrap_or_default();
    let mut buf = vec![0u32; size.0 * size.1];
    // The first pass lays out, the second draws with the sizes known.
    for _ in 0..2 {
        let out = ctx.run_ui(input(), |ui| ui_panel(ui, p, &mut typed, &mut Vec::new()));
        textures.set(&out.textures_delta);
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let bg = ctx.global_style().visuals.panel_fill;
        raster::paint(&mut buf, size.0, size.1, [bg.r(), bg.g(), bg.b()], &prims, out.pixels_per_point, &textures);
        textures.free(out.textures_delta);
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_paints_off_screen() {
        let cfg = crate::config::Config::new_at(&std::env::temp_dir().join("m2launch-gui-test/none.ini"));
        let p = Panel::new(cfg, Vec::new(), None);
        let buf = frame(&p, (600, 480));
        let bg = buf[600 * 479 + 599];
        let ink = buf.iter().filter(|&&c| c != bg).count();
        // The heading, the labels and the buttons: some thousands of pixels.
        assert!(ink > 3000 && ink < 600 * 480 / 2, "{ink}");
        if let Some(out) = std::env::var_os("M2LAUNCH_GUI_PPM") {
            let mut ppm = b"P6\n600 480\n255\n".to_vec();
            for c in &buf {
                ppm.extend([(c >> 16) as u8, (c >> 8) as u8, *c as u8]);
            }
            std::fs::write(out, ppm).unwrap();
        }
    }
}
