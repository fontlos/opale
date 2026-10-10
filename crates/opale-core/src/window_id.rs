//! Stable window identifiers.

/// An opaque window identifier owned by the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(u64);

impl WindowId {
    /// Create an identifier from a runner-provided value.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// The raw runner-provided value.
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_raw_value() {
        assert_eq!(WindowId::new(7).get(), 7);
    }
}
