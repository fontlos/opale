//! Declarative [`Container`] view built on the shared [`BoxStyle`] / [`Styled`] foundation.

use opale_core::NodeId;
use opale_core::layout::Alignment;

use super::styled::{BoxStyle, Interactive, Styled};
use crate::mount::{AnyView, MountCx, View};

/// A versatile declarative box container supporting background, border, shadow,
/// inner padding, sizing, child alignment, interaction callbacks, and reactive bindings.
#[derive(Default)]
pub struct Container {
    child: Option<AnyView>,
    style: BoxStyle,
}

/// Create an empty [`Container`] box. Attach an optional child with [`.child(...)`](Container::child).
pub fn container() -> Container {
    Container::default()
}

/// Semantic alias for an empty leaf [`Container`] (useful for styled bars, dots, dividers, and icons).
pub fn rect() -> Container {
    Container::default()
}

impl Container {
    /// Attach a single child view inside this container.
    pub fn child(mut self, child: impl View) -> Self {
        self.child = Some(child.into_any());
        self
    }

    /// Align the child inside this container's inner bounds.
    pub fn align(mut self, alignment: Alignment) -> Self {
        self.style.set_alignment(alignment);
        self
    }

    /// Center the child inside this container's inner bounds.
    pub fn align_center(self) -> Self {
        self.align(Alignment::CENTER)
    }
}

impl Styled for Container {
    fn box_style_mut(&mut self) -> &mut BoxStyle {
        &mut self.style
    }
}

impl Interactive for Container {}

impl View for Container {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let child_id = self.child.map(|child| child.mount(cx));
        self.style.mount_with_child(cx, child_id)
    }
}
