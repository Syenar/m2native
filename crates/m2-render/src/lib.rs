//! m2-render: a wgpu renderer that draws Majesty 2 maps and models the way
//! the original GEM engine (render.dll, scene.dll) does. See docs/rendering.md.

pub mod buildings;
pub mod camera;
pub mod decal;
pub mod effects;
pub mod env;
pub mod fog;
pub mod gamma;
pub mod gpu;
pub mod grass;
pub mod material;
pub mod post;
pub mod scene;
pub mod shadow;
pub mod texture;
pub mod vertex;

pub use gpu::{Gpu, Renderer, View};
pub use scene::{load, LoadOptions, Scene};
pub use vertex::Vertex;
