//! The one vertex format every draw uses. Static geometry is placed in world
//! space on the CPU (positions, normals and tangents already transformed), so
//! the shaders see world-space data with an identity world matrix.

/// A world-space vertex.
///
/// * `uv`: texture coordinates before the material's UV transform.
/// * `uv1`: second texture coordinates, or for wind-swayed geometry
///   (`WIND_GLOBAL`) the per-vertex wind parameters `(scale, phase)`.
/// * `color`: vertex colour RGBA in 0..1 (D3DCOLOR bytes / 255).
/// * `tangent`: xyz tangent and w handedness, for bump-mapped materials.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub uv1: [f32; 2],
    pub color: [f32; 4],
    pub tangent: [f32; 4],
}
