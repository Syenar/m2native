//! Majesty 2 interface: the enGUIne layouts of `interface/enguine`.
//!
//! The game's GUI lives in Majesty2.exe (the statically linked `GUI::`
//! classes); `ui.dll` is a separate developer toolkit. This crate reads the
//! same data the executable reads:
//!
//! * [`skin::Skin`]: `folders.xml`, the skin and window registry, default
//!   property values, templates, colours, textures, texture units, texture
//!   sets and fonts;
//! * [`loc::Localization`]: `locdata.md` and loose `*.loctable.xml` files;
//! * [`widget::Component`]: component trees from window layouts, with the
//!   alignment and rectangle rules of the executable;
//! * [`gui::Gui`] and [`gui::Window`]: drawing to a [`draw::DrawList`] and
//!   routing mouse input to component messages;
//! * [`draw::Canvas`]: a CPU rasterizer for off-screen shots, and the
//!   [`draw::Painter`] trait for a GPU renderer.
//!
//! Addresses in the docs are Majesty2.exe virtual addresses (image base
//! 0x400000), see `docs/ui.md`.

pub mod controls;
pub mod draw;
pub mod dynamic;
pub mod edit;
pub mod gui;
pub mod hint;
pub mod image;
pub mod list;
pub mod loc;
pub mod skin;
pub mod text;
pub mod widget;
pub mod xml;

pub use draw::{Canvas, DrawCmd, DrawList, Painter, Quad, TextureStore};
pub use gui::{ButtonState, Font, Gui, Input, MouseButton, UiEvent, Window};
pub use image::Image;
pub use list::{ListGeometry, ListItem};
pub use loc::Localization;
pub use skin::Skin;
pub use widget::{Component, Props, Rect, Value};
