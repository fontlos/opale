//! Per-node invalidation flags and upward subtree bubbling helpers.

use std::ops::{BitOr, BitOrAssign};

/// Bitmask tracking which pipeline stages need recomputation for a node or its subtree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DirtyFlags(u8);

impl DirtyFlags {
    /// No pipeline stage is dirty.
    pub const NONE: Self = Self(0);
    /// This node's own layout must be recomputed.
    pub const LAYOUT: Self = Self(1 << 0);
    /// This node's own paint commands must be re-recorded.
    pub const PAINT: Self = Self(1 << 1);
    /// This node's compositing transform or scroll offset changed.
    pub const TRANSFORM: Self = Self(1 << 2);
    /// This node's accessibility semantics changed.
    pub const A11Y: Self = Self(1 << 3);
    /// At least one descendant requires layout recomputation.
    pub const SUBTREE_LAYOUT: Self = Self(1 << 4);
    /// At least one descendant requires paint re-recording.
    pub const SUBTREE_PAINT: Self = Self(1 << 5);
    /// At least one descendant requires an accessibility update.
    pub const SUBTREE_A11Y: Self = Self(1 << 6);
    /// At least one descendant updated its compositing transform or scroll offset.
    pub const SUBTREE_TRANSFORM: Self = Self(1 << 7);

    /// Initial flags applied to a freshly inserted node.
    pub const INITIAL: Self = Self(
        Self::LAYOUT.0
            | Self::PAINT.0
            | Self::A11Y.0
            | Self::SUBTREE_LAYOUT.0
            | Self::SUBTREE_PAINT.0
            | Self::SUBTREE_A11Y.0,
    );

    /// Whether no flags are set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether every bit in `other` is present in `self`.
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Whether any bit in `other` is present in `self`.
    pub const fn intersects(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    /// Insert all bits from `other`.
    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    /// Remove all bits present in `other`.
    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }

    /// Whether any layout, paint, or transform flag requires redrawing the window.
    pub const fn needs_redraw(self) -> bool {
        self.intersects(Self(
            Self::LAYOUT.0
                | Self::SUBTREE_LAYOUT.0
                | Self::PAINT.0
                | Self::SUBTREE_PAINT.0
                | Self::TRANSFORM.0
                | Self::SUBTREE_TRANSFORM.0,
        ))
    }

    /// Convert local dirty flags into the corresponding ancestor `SUBTREE_*` bits.
    pub const fn subtree_bubble(self) -> Self {
        let mut out = 0u8;
        if self.intersects(Self(Self::LAYOUT.0 | Self::SUBTREE_LAYOUT.0)) {
            out |= Self::SUBTREE_LAYOUT.0;
        }
        if self.intersects(Self(
            Self::PAINT.0 | Self::SUBTREE_PAINT.0 | Self::TRANSFORM.0 | Self::SUBTREE_TRANSFORM.0,
        )) {
            out |= Self::SUBTREE_PAINT.0;
        }
        if self.intersects(Self(Self::TRANSFORM.0 | Self::SUBTREE_TRANSFORM.0)) {
            out |= Self::SUBTREE_TRANSFORM.0;
        }
        if self.intersects(Self(Self::A11Y.0 | Self::SUBTREE_A11Y.0)) {
            out |= Self::SUBTREE_A11Y.0;
        }
        Self(out)
    }
}

impl BitOr for DirtyFlags {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for DirtyFlags {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bubbles_local_flags_to_subtree_bits() {
        assert_eq!(
            DirtyFlags::LAYOUT.subtree_bubble(),
            DirtyFlags::SUBTREE_LAYOUT
        );
        assert_eq!(
            DirtyFlags::PAINT.subtree_bubble(),
            DirtyFlags::SUBTREE_PAINT
        );
        assert_eq!(
            (DirtyFlags::LAYOUT | DirtyFlags::PAINT).subtree_bubble(),
            DirtyFlags::SUBTREE_LAYOUT | DirtyFlags::SUBTREE_PAINT
        );
        assert_eq!(
            DirtyFlags::TRANSFORM.subtree_bubble(),
            DirtyFlags::SUBTREE_PAINT | DirtyFlags::SUBTREE_TRANSFORM
        );
    }
}
