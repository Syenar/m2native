//! m2view: look at Majesty 2 models and maps from the player's own install,
//! drawn by m2-render the way the game draws them.
//!
//!   m2view [--game DIR] [--expansion N] NAME [--anim CLIP] [--frame N]
//!          [--at X Y Z DIST] [--yaw DEG] [--pitch DEG] [--time SECONDS]
//!          [--size WxH] [--no-sky] [--no-fog] [--no-grass] [--no-fx]
//!          [--cube-reflection] [--building-health PCT | --construct PCT]
//!          [--fullscreen | --windowed] [--shot OUT.png]
//!
//! NAME is a `.mesh` file, a folder that holds one (`entity/units/citizens/caravan`),
//! or a map folder (`map/multiplayer_missions/mp_01`). Maps open on the game's
//! start view (the castle door) with the game camera, its zoom and pitch
//! limits; `--at`, `--yaw` or `--pitch` place the camera freely. With `--shot`
//! the view is rendered once off screen to a PNG; `--time` sets the moment
//! shown (water, wind, effects). `--building-health` moves every building's
//! health from its map value to PCT (pieces break off or are built as in the
//! game); `--construct` shows every building as freshly placed and built up
//! to PCT.
//!
//! Controls as in the game: middle drag turns, the wheel zooms (Ctrl and
//! Shift for steps of 7.5 and 0.5), arrows or WASD scroll. Left drag also
//! turns; R resets the view.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use glam::Vec3;
use m2_render::camera::{CameraConfig, GameCamera, ZRange};
use m2_render::effects::{Effects, SceneWorld};
use m2_render::buildings::PieceView;
use m2_render::{gpu, LoadOptions, Renderer, Scene, View};
use m2_vfs::{Edition, Vfs};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

/// The game camera and what it needs from the scene: the heights that
/// bound its near and far planes, the ground under it and the map's
/// camera rect.
struct Cam {
    cam: GameCamera,
    home: GameCamera,
    heights: ZRange,
    bounds: Option<[f32; 4]>,
    water: f32,
}

impl Cam {
    fn new(scene: &Scene, cfg: CameraConfig, free: bool) -> Cam {
        let mut heights = ZRange::default();
        if let Some(hm) = &scene.heightmap {
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for y in 0..hm.height as usize {
                for x in 0..hm.width as usize {
                    let h = hm.height_m(x, y);
                    lo = lo.min(h);
                    hi = hi.max(h);
                }
            }
            heights.include_heightmap(lo, hi);
        }
        let mut cam = GameCamera::new(cfg);
        // A free camera has no distance, pitch or map limits (cam_clip 0).
        cam.cfg.clip &= !free && scene.heightmap.is_some();
        match scene.castle {
            Some((castle, door)) => cam.start_at(castle, door),
            None if scene.heightmap.is_some() => {
                cam.target = (scene.min + scene.max) * 0.5;
                cam.target.z = 0.0;
                cam.distance = 43.6;
            }
            None => {
                // A lone model: frame its bounds.
                cam.target = (scene.min + scene.max) * 0.5;
                cam.distance = ((scene.max - scene.min).length() * 0.5).max(0.1) * 2.6;
                cam.pitch = 0.5;
                cam.yaw = 0.8;
            }
        }
        let mut c = Cam { home: cam.clone(), cam, heights, bounds: scene.camera_rect, water: scene.water_altitude };
        // The start settles on the first update; the lift follows one frame behind.
        c.update(scene, 1.0);
        c.update(scene, 1.0);
        c.home = c.cam.clone();
        c
    }

    fn update(&mut self, scene: &Scene, dt_cs: f32) {
        let water = self.water;
        // Waterize(LandAltitude): the camera rides on the water surface.
        let ground = |x: f32, y: f32| scene.heightmap.as_ref().map_or(0.0, |h| h.ground(x, y).max(water));
        self.cam.update(dt_cs, &ground, self.bounds);
    }

    fn view(&self, scene: &Scene, w: u32, h: u32, time: f32) -> View {
        let mut z = self.heights;
        z.haze_end = scene.env.haze_range(self.cam.distance).map(|r| r.1);
        let (proj, _, _) = self.cam.projection(w, h, &z);
        let (rproj, _, _) = self.cam.reflection_projection(w, h, &z, self.water);
        View {
            view: self.cam.view(),
            proj,
            eye: self.cam.eye(),
            distance: self.cam.distance,
            time,
            reflection: Some((self.cam.reflected_view(self.water), rproj)),
            target: self.cam.target,
            heights: [z.min_height, z.max_height],
        }
    }
}

/// Tick the effects by `ms` and upload this frame's sprites.
fn effects_frame(fx: &mut Effects, vfs: &Vfs, scene: &Scene, r: &mut Renderer, cam: &GameCamera, ms: u32) {
    // The preset's wind velocity drives force.wind.
    let world = SceneWorld { heightmap: scene.heightmap.as_ref(), water: scene.water_altitude, wind: scene.env.wind.speed };
    fx.advance(ms, 50, &world);
    let d = fx.build(vfs, r, cam.eye(), cam.target);
    r.set_dynamic(&d);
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
    vfs: Vfs,
    fx: Option<Effects>,
    drag: Option<MouseButton>,
    last: Option<(f64, f64)>,
    keys: [bool; 4],
    start: std::time::Instant,
    frame_at: std::time::Instant,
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
        self.frame_at = std::time::Instant::now();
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
                if let (Some(MouseButton::Middle | MouseButton::Left), Some((lx, ly))) = (self.drag, self.last) {
                    self.cam.cam.rotate_pixels((position.x - lx) as f32, (position.y - ly) as f32);
                }
                self.last = Some((position.x, position.y));
            }
            // The game ignores the wheel while the middle button is held.
            WindowEvent::MouseWheel { delta, .. } if self.drag != Some(MouseButton::Middle) => {
                let notches = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y.round() as i32,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 120.0).round() as i32,
                };
                self.cam.cam.zoom_wheel(notches, self.modifiers.control_key(), self.modifiers.shift_key());
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                let key = match &event.logical_key {
                    Key::Named(NamedKey::ArrowUp) => Some(0),
                    Key::Named(NamedKey::ArrowDown) => Some(1),
                    Key::Named(NamedKey::ArrowLeft) => Some(2),
                    Key::Named(NamedKey::ArrowRight) => Some(3),
                    Key::Character(c) => ["w", "s", "a", "d"].iter().position(|k| c.eq_ignore_ascii_case(k)),
                    _ => None,
                };
                if let Some(k) = key {
                    self.keys[k] = down;
                    let [up, dn, lf, rt] = self.keys.map(i32::from);
                    self.cam.cam.set_scroll_keys(up - dn, rt - lf);
                }
                if !down {
                    return;
                }
                match event.logical_key {
                    Key::Named(NamedKey::Enter) if self.modifiers.alt_key() && !event.repeat => {
                        self.fullscreen = !self.fullscreen;
                        window.set_fullscreen(display_mode(self.fullscreen));
                    }
                    Key::Named(NamedKey::Escape) => el.exit(),
                    Key::Character(c) if c.eq_ignore_ascii_case("r") => self.cam.cam = self.cam.home.clone(),
                    _ => {}
                }
            }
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
                let now = std::time::Instant::now();
                let ms = now.duration_since(self.frame_at).as_millis().min(1000) as u32;
                self.frame_at = now;
                // The controller runs on wall-clock centiseconds, at most 50 a frame.
                self.cam.update(&self.scene, (ms as f32 * 0.1).min(50.0));
                let t = self.start.elapsed().as_secs_f32();
                if let Some(skin) = self.scene.skin.as_ref().filter(|s| s.frame_count() > 1) {
                    skin.pose((t * skin.fps) % (skin.frame_count() - 1) as f32, &mut self.scene.vertices);
                    r.update_vertices(&self.scene.vertices);
                }
                if let Some(fx) = &mut self.fx {
                    effects_frame(fx, &self.vfs, &self.scene, r, &self.cam.cam, ms);
                }
                let view = frame.texture.create_view(&Default::default());
                r.render(&view, config.format, config.width, config.height, &self.cam.view(&self.scene, config.width, config.height, t));
                r.queue.present(frame);
                // Water, wind, effects and the camera move: keep drawing.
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
    // The configured install, else the best Steam/GOG install found on this system.
    m2_launch::default_install()
}

const USAGE: &str = "usage: m2view [--game DIR] [--expansion N] NAME [--anim CLIP] [--frame N] [--at X Y Z DIST] [--yaw DEG] [--pitch DEG] \
                     [--time S] [--size WxH] [--no-sky] [--no-fog] [--no-grass] [--no-fx] [--cube-reflection] \
                     [--building-health PCT | --construct PCT] [--fullscreen | --windowed] [--shot OUT.png]";

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut game, mut edition, mut name, mut shot) = (None, Edition::Base, None, None);
    let (mut anim, mut frame, mut time) = (None, 0f32, 2f32);
    let (mut at, mut yaw, mut pitch): (Option<[f32; 4]>, Option<f32>, Option<f32>) = (None, None, None);
    let mut size = (1280u32, 720u32);
    let (mut fullscreen, mut fx) = (false, true);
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
            "--no-fog" => opts.fog = false,
            "--no-grass" => opts.grass = false,
            "--no-fx" => fx = false,
            "--cube-reflection" => opts.real_reflection = false,
            "--building-health" => opts.pieces = PieceView::Health(args.next().context("--building-health PCT")?.parse()?),
            "--construct" => opts.pieces = PieceView::Construct(args.next().context("--construct PCT")?.parse()?),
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
    let free = at.is_some() || yaw.is_some() || pitch.is_some();
    let mut cam = Cam::new(&scene, CameraConfig::load(&vfs), free);
    if free {
        if let Some([x, y, z, d]) = at {
            cam.cam.target = Vec3::new(x, y, z);
            cam.cam.distance = d;
        }
        if let Some(y) = yaw {
            cam.cam.yaw = y;
        }
        if let Some(p) = pitch {
            cam.cam.pitch = p;
        }
        cam.home = cam.cam.clone();
    }
    if std::env::var_os("M2VIEW_DEBUG").is_some() {
        for p in &scene.fx {
            eprintln!("fx {} at {:?}", p.def_path, p.matrix.pos);
        }
    }
    let mut fx = (fx && !scene.fx.is_empty()).then(|| Effects::new(&vfs, &scene.fx));
    if let Some(f) = &fx {
        for (p, e) in f.failed.iter().take(5) {
            eprintln!("effect {p}: {e}");
        }
    }
    if let Some(out) = shot {
        let g = gpu::Gpu::headless()?;
        let mut r = Renderer::new(g.device, g.queue, &scene);
        if let Some(f) = &mut fx {
            effects_frame(f, &vfs, &scene, &mut r, &cam.cam, (time * 1000.0) as u32);
            println!("{} effects, {} particles", f.len(), f.particle_count());
        }
        let pixels = r.capture(size.0, size.1, &cam.view(&scene, size.0, size.1, time))?;
        gpu::save_png(&out, size.0, size.1, &pixels)?;
        println!("wrote {out}");
        return Ok(());
    }
    let el = EventLoop::new()?;
    let now = std::time::Instant::now();
    let mut app = App {
        scene,
        instance: Some(wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle())),
        state: None,
        cam,
        vfs,
        fx,
        drag: None,
        last: None,
        keys: [false; 4],
        start: now,
        frame_at: now,
        fullscreen,
        modifiers: ModifiersState::empty(),
    };
    el.run_app(&mut app)?;
    Ok(())
}
