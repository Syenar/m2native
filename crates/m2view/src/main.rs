//! m2view: look at Majesty 2 models and maps from the player's own install,
//! drawn by m2-render the way the game draws them.
//!
//!   m2view [--game DIR] [--expansion N] NAME [--anim CLIP] [--frame N]
//!          [--at X Y Z DIST] [--yaw DEG] [--pitch DEG] [--time SECONDS]
//!          [--size WxH] [--fullscreen | --windowed] [--shot OUT.png]
//!
//! NAME is a `.mesh` file, a folder that holds one (`entity/units/citizens/caravan`),
//! or a map folder (`map/multiplayer_missions/mp_01`). With `--shot` the view is
//! rendered once off screen and written to a PNG instead of opening a window.
//!
//! Controls: left drag rotates, right drag pans, wheel zooms, R resets.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use glam::{Mat4, Vec3};
use m2_render::{gpu, LoadOptions, Renderer, Scene, View};
use m2_vfs::{Edition, Vfs};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

/// The game camera's field of view (65 degrees, horizontal at 4:3).
const FOV: f32 = 1.134_464;

/// An orbit camera with the game's eye formula and projection.
#[derive(Clone, Copy, Debug)]
struct Cam {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    dist: f32,
}

impl Cam {
    /// Frame a model's bounds.
    fn framing(s: &Scene) -> Cam {
        let center = (s.min + s.max) * 0.5;
        let radius = ((s.max - s.min).length() * 0.5).max(0.1);
        Cam { target: center, yaw: 0.8, pitch: 0.5, dist: radius * 2.6 }
    }

    /// The game's start view of a map: the castle seen from its door side
    /// at distance 43.6, pitch 0.76.
    fn game_start(s: &Scene) -> Option<Cam> {
        let (castle, door) = s.castle?;
        let d = door.map_or(Vec3::new(0.0, -1.0, 0.0), |d| d - castle);
        let yaw = d.x.atan2(d.y);
        Some(Cam { target: castle, yaw, pitch: 0.76, dist: 43.6 })
    }

    fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target + Vec3::new(sy * cp, cy * cp, sp) * self.dist
    }

    fn view(&self, w: u32, h: u32, time: f32) -> View {
        let aspect = w as f32 / h.max(1) as f32;
        // m11 = 1 / (0.75 tan(FOV/2)) whatever the aspect; m00 = m11 / aspect.
        let fov_y = 2.0 * (0.75 * (FOV * 0.5).tan()).atan();
        let near = if self.dist < 25.0 || self.pitch < 0.1745 { 0.4 } else { 1.0 };
        let far = (self.dist + 5000.0).max(near + 1.0);
        let eye = self.eye();
        View {
            view: Mat4::look_at_lh(eye, self.target, Vec3::Z),
            proj: Mat4::perspective_lh(fov_y, aspect, near, far),
            eye,
            distance: self.dist,
            time,
        }
    }
}

/// Fullscreen is borderless windowed: a window covering the monitor, so
/// switching away (Alt+Tab) is instant. Alt+Enter toggles it.
fn display_mode(fullscreen: bool) -> Option<Fullscreen> {
    fullscreen.then_some(Fullscreen::Borderless(None))
}

struct App {
    scene: Scene,
    instance: Option<wgpu::Instance>,
    state: Option<(Arc<Window>, wgpu::Surface<'static>, wgpu::SurfaceConfiguration, Renderer)>,
    cam: Cam,
    home: Cam,
    drag: Option<MouseButton>,
    last: Option<(f64, f64)>,
    start: std::time::Instant,
    fullscreen: bool,
    modifiers: ModifiersState,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let Some(instance) = self.instance.take() else { return };
        let window = Arc::new(
            el.create_window(
                Window::default_attributes().with_title(format!("m2view - {}", self.scene.title)).with_fullscreen(display_mode(self.fullscreen)),
            )
            .expect("window"),
        );
        let surface = instance.create_surface(window.clone()).expect("surface");
        let g = match pollster::block_on(gpu::Gpu::new(instance, Some(&surface))) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("{e:#}");
                el.exit();
                return;
            }
        };
        let size = window.inner_size();
        let mut config = surface.get_default_config(&g.adapter, size.width.max(1), size.height.max(1)).expect("surface config");
        // Shading is in gamma space like the original: present without sRGB encoding.
        let caps = surface.get_capabilities(&g.adapter);
        if let Some(f) = caps.formats.iter().find(|f| f.remove_srgb_suffix() == **f) {
            config.format = *f;
        }
        surface.configure(&g.device, &config);
        let r = Renderer::new(g.device, g.queue, &self.scene);
        self.state = Some((window, surface, config, r));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some((window, surface, config, r)) = self.state.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                config.width = s.width.max(1);
                config.height = s.height.max(1);
                surface.configure(&r.device, config);
                window.request_redraw();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.drag = (state == ElementState::Pressed).then_some(button);
                self.last = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let (Some(b), Some((lx, ly))) = (self.drag, self.last) {
                    let (dx, dy) = ((position.x - lx) as f32, (position.y - ly) as f32);
                    match b {
                        MouseButton::Left | MouseButton::Middle => {
                            // The game turns 0.2 degrees per pixel.
                            self.cam.yaw += dx * 0.003_490_658_5;
                            self.cam.pitch = (self.cam.pitch + dy * 0.003_490_658_5).clamp(-1.5, 1.5);
                        }
                        _ => {
                            let fwd = (self.cam.target - self.cam.eye()).normalize();
                            let right = Vec3::Z.cross(fwd).normalize_or_zero();
                            let up = fwd.cross(right);
                            let k = self.cam.dist * 0.0015;
                            self.cam.target += (-right * dx + up * dy) * k;
                        }
                    }
                    window.request_redraw();
                }
                self.last = Some((position.x, position.y));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                self.cam.dist = (self.cam.dist * 0.9f32.powf(y)).max(0.05);
                window.request_redraw();
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => match event.logical_key {
                Key::Named(NamedKey::Enter) if self.modifiers.alt_key() && !event.repeat => {
                    self.fullscreen = !self.fullscreen;
                    window.set_fullscreen(display_mode(self.fullscreen));
                }
                Key::Named(NamedKey::Escape) => el.exit(),
                Key::Character(c) if c.eq_ignore_ascii_case("r") => {
                    self.cam = self.home;
                    window.request_redraw();
                }
                _ => {}
            },
            WindowEvent::RedrawRequested => {
                let frame = match surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                    wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                        surface.configure(&r.device, config);
                        window.request_redraw();
                        return;
                    }
                    _ => return,
                };
                let t = self.start.elapsed().as_secs_f32();
                if let Some(skin) = self.scene.skin.as_ref().filter(|s| s.frame_count() > 1) {
                    skin.pose((t * skin.fps) % (skin.frame_count() - 1) as f32, &mut self.scene.vertices);
                    r.update_vertices(&self.scene.vertices);
                }
                let view = frame.texture.create_view(&Default::default());
                r.render(&view, config.format, config.width, config.height, &self.cam.view(config.width, config.height, t));
                r.queue.present(frame);
                // Water, wind and animations move: keep drawing.
                window.request_redraw();
            }
            _ => {}
        }
    }
}

fn default_install() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    if let Ok(p) = Vfs::find_install(&cwd) {
        return Some(p);
    }
    [
        r"C:\Program Files (x86)\Steam\steamapps\common\Majesty 2 Collection",
        r"D:\SteamLibrary\steamapps\common\Majesty 2 Collection",
        r"C:\GOG Games\Majesty 2 Collection",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.join("Majesty2.exe").is_file())
}

const USAGE: &str = "usage: m2view [--game DIR] [--expansion N] NAME [--anim CLIP] [--frame N] [--at X Y Z DIST] [--yaw DEG] [--pitch DEG] \
                     [--time S] [--size WxH] [--fullscreen | --windowed] [--shot OUT.png]";

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut game, mut edition, mut name, mut shot) = (None, Edition::Base, None, None);
    let (mut anim, mut frame, mut time) = (None, 0f32, 2f32);
    let (mut at, mut yaw, mut pitch): (Option<[f32; 4]>, Option<f32>, Option<f32>) = (None, None, None);
    let mut size = (1280u32, 720u32);
    let mut fullscreen = false;
    let mut opts = LoadOptions::default();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--game" => game = args.next().map(PathBuf::from),
            "--expansion" => edition = Edition::Expansion(args.next().context("--expansion N")?.parse()?),
            "--shot" => shot = args.next(),
            "--fullscreen" => fullscreen = true,
            "--windowed" => fullscreen = false,
            "--anim" => anim = args.next(),
            "--frame" => frame = args.next().context("--frame N")?.parse()?,
            "--time" => time = args.next().context("--time S")?.parse()?,
            "--yaw" => yaw = Some(args.next().context("--yaw DEG")?.parse::<f32>()?.to_radians()),
            "--pitch" => pitch = Some(args.next().context("--pitch DEG")?.parse::<f32>()?.to_radians()),
            "--no-sky" => opts.sky = false,
            "--cube-reflection" => opts.real_reflection = false,
            "--size" => {
                let s = args.next().context("--size WxH")?;
                let (w, h) = s.split_once('x').context("--size WxH")?;
                size = (w.parse()?, h.parse()?);
            }
            "--at" => {
                let mut v = [0f32; 4];
                for x in &mut v {
                    *x = args.next().context("--at X Y Z DIST")?.parse()?;
                }
                at = Some(v);
            }
            _ => name = Some(a),
        }
    }
    let name = name.context(USAGE)?;
    let game = game.or_else(default_install).context("Majesty 2 install not found; pass --game DIR")?;
    let vfs = Vfs::mount_install(&game, edition)?;
    let mut scene = m2_render::load(&vfs, &name, anim.as_deref(), &opts)?;
    if let Some(skin) = &scene.skin {
        let mut v = std::mem::take(&mut scene.vertices);
        skin.pose(frame, &mut v);
        scene.vertices = v;
    }
    println!(
        "{}: {} vertices, {} triangles, {} draws, {} textures, environment {:?}",
        scene.title,
        scene.vertices.len(),
        scene.indices.len() / 3,
        scene.draws.len(),
        scene.textures.len() - 1,
        scene.env.name
    );
    let mut cam = Cam::game_start(&scene).unwrap_or_else(|| Cam::framing(&scene));
    if let Some([x, y, z, d]) = at {
        cam.target = Vec3::new(x, y, z);
        cam.dist = d;
    }
    if let Some(y) = yaw {
        cam.yaw = y;
    }
    if let Some(p) = pitch {
        cam.pitch = p;
    }
    if let Some(out) = shot {
        let g = gpu::Gpu::headless()?;
        let mut r = Renderer::new(g.device, g.queue, &scene);
        let pixels = r.capture(size.0, size.1, &cam.view(size.0, size.1, time))?;
        gpu::save_png(&out, size.0, size.1, &pixels)?;
        println!("wrote {out}");
        return Ok(());
    }
    let el = EventLoop::new()?;
    let mut app = App {
        scene,
        instance: Some(wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle())),
        state: None,
        cam,
        home: cam,
        drag: None,
        last: None,
        start: std::time::Instant::now(),
        fullscreen,
        modifiers: ModifiersState::empty(),
    };
    el.run_app(&mut app)?;
    Ok(())
}
