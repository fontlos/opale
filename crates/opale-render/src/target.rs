//! Window surface and offscreen render target identifiers.

/// Identifier for a window-backed surface owned by a [`Renderer`](crate::Renderer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceId(u64);

impl SurfaceId {
    /// Create a surface identifier from a backend-defined value.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The backend-defined value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Identifier for an offscreen render target owned by a [`Renderer`](crate::Renderer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OffscreenId(u64);

impl OffscreenId {
    /// Create an offscreen target identifier from a backend-defined value.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The backend-defined value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// The destination target for a [`Renderer::render`](crate::Renderer::render) call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RenderTarget {
    /// A native OS window surface.
    Window(SurfaceId),
    /// A headless offscreen target supporting pixel readback.
    Offscreen(OffscreenId),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_ids_round_trip_raw_values() {
        assert_eq!(SurfaceId::new(7).get(), 7);
        assert_eq!(OffscreenId::new(9).get(), 9);
    }
}
