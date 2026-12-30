//! Error types returned by [`Renderer`](crate::Renderer) backends.

use std::error::Error;
use std::fmt;

use opale_platform::PhysicalSize;
use opale_scene::resource::FontId;

use crate::{OffscreenId, SurfaceId};

/// Errors returned by a [`Renderer`](crate::Renderer).
#[derive(Debug)]
#[non_exhaustive]
pub enum RenderError {
    /// The window surface identifier is not known to this renderer.
    SurfaceNotFound(SurfaceId),
    /// The offscreen target identifier is not known to this renderer.
    OffscreenNotFound(OffscreenId),
    /// The requested surface or offscreen target size exceeds backend limits.
    InvalidSurfaceSize(PhysicalSize),
    /// The uploaded image size is empty or exceeds backend limits.
    InvalidImageSize(PhysicalSize),
    /// The uploaded font data is invalid or the collection face index is out of bounds.
    InvalidFontData(FontId),
    /// The backend does not support the requested operation.
    Unsupported(String),
    /// An error from the underlying graphics or presentation API.
    Backend(Box<dyn Error + Send + Sync + 'static>),
}

impl RenderError {
    /// Wrap an error from the underlying graphics API.
    pub fn backend(error: impl Into<Box<dyn Error + Send + Sync + 'static>>) -> Self {
        Self::Backend(error.into())
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SurfaceNotFound(id) => write!(f, "surface {id:?} not found"),
            Self::OffscreenNotFound(id) => write!(f, "offscreen target {id:?} not found"),
            Self::InvalidSurfaceSize(size) => {
                write!(f, "invalid surface size {}x{}", size.width(), size.height())
            }
            Self::InvalidImageSize(size) => {
                write!(f, "invalid image size {}x{}", size.width(), size.height())
            }
            Self::InvalidFontData(id) => write!(f, "invalid font data for {id:?}"),
            Self::Unsupported(message) => {
                write!(f, "unsupported renderer operation: {message}")
            }
            Self::Backend(error) => write!(f, "renderer backend error: {error}"),
        }
    }
}

impl Error for RenderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Backend(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_error_is_send_sync_and_preserves_backend_source() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<RenderError>();

        let error = RenderError::backend(std::io::Error::other("boom"));
        assert!(Error::source(&error).is_some());
        assert!(error.to_string().contains("boom"));
    }
}
