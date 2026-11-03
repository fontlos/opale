//! Pointer device identifiers, buttons, and scroll deltas.

/// A stable identifier for a pointer stream (mouse, touch contact, or pen).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PointerId(u64);

impl PointerId {
    /// The default primary pointer (typically the main mouse cursor).
    pub const PRIMARY: Self = Self(0);

    /// Create a pointer identifier from a raw value.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// Return the underlying raw identifier value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl Default for PointerId {
    fn default() -> Self {
        Self::PRIMARY
    }
}

/// The hardware source of a pointer event.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PointerType {
    /// A mouse or trackpad cursor.
    #[default]
    Mouse,
    /// A direct touch contact.
    Touch,
    /// A stylus or pen input device.
    Pen,
}

/// A mouse or pointer button.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerButton {
    /// The primary (typically left) button.
    Left,
    /// The secondary (typically right) button.
    Right,
    /// The middle or wheel button.
    Middle,
    /// The navigation back button.
    Back,
    /// The navigation forward button.
    Forward,
    /// An extra platform-defined button code.
    Other(u16),
}

/// A scroll wheel or trackpad pan delta.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollDelta {
    /// Discrete line-based scroll increments.
    Lines {
        /// Horizontal lines.
        x: f64,
        /// Vertical lines.
        y: f64,
    },
    /// Smooth pixel-based scroll delta in logical pixels.
    Pixels {
        /// Horizontal logical pixels.
        x: f64,
        /// Vertical logical pixels.
        y: f64,
    },
}
