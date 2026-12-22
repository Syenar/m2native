//! m2-render: a wgpu renderer that draws Majesty 2 maps and models the way
//! the original GEM engine (render.dll, scene.dll) does. See docs/rendering.md.

pub mod env;
pub mod gpu;
pub mod material;
pub mod scene;
pub mod texture;
pub mod vertex;

pub use gpu::{Gpu, Renderer, View};
pub use scene::{load, LoadOptions, Scene};
pub use vertex::Vertex;
