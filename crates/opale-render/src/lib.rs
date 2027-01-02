//! Renderer contract for Opale.
//!
//! A renderer consumes a [`Scene`](opale_scene::Scene) display list and renders
//! it into either a native window surface ([`RenderTarget::Window`]) or an
//! offscreen pixel buffer ([`RenderTarget::Offscreen`]). Backends (CPU, GPU,
//! Web) implement [`Renderer`].

mod error;
mod renderer;
mod types;

pub use error::RenderError;
pub use opale_platform::{NativeWindow, PhysicalSize};
pub use renderer::{NoopRenderer, Renderer};
pub use types::{Capabilities, Frame, OffscreenId, RenderTarget, RgbaImage, SurfaceId};
