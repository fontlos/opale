//! Declarative layout containers (`row`, `column`, `stack`, and `spacer`) with shared box styling.

use opale_core::NodeId;
use opale_core::layout::{AlignItems, Alignment, Justify};
use opale_core::widget::{Flex as CoreFlex, Stack as CoreStack};

use super::box_style::{BoxStyle, impl_box_style_methods};
use super::ext::ViewExt;
use crate::mount::{AnyView, Empty, MountCx, View};

/// Generate shared flex `justify_*` / `align_*` / `stretch` shortcut methods delegating to `self.justify` and `self.align`.
macro_rules! impl_flex_align_shortcuts {
    () => {
        /// Pack children at the start of the main axis.
        pub fn justify_start(self) -> Self {
            self.justify(opale_core::layout::Justify::Start)
        }

        /// Center children along the main axis.
        pub fn justify_center(self) -> Self {
            self.justify(opale_core::layout::Justify::Center)
        }

        /// Pack children at the end of the main axis.
        pub fn justify_end(self) -> Self {
            self.justify(opale_core::layout::Justify::End)
        }

        /// Distribute free space evenly between children along the main axis.
        pub fn justify_between(self) -> Self {
            self.justify(opale_core::layout::Justify::SpaceBetween)
        }

        /// Distribute free space evenly before, between, and after children along the main axis.
        pub fn justify_evenly(self) -> Self {
            self.justify(opale_core::layout::Justify::SpaceEvenly)
        }

        /// Align children to the start of the cross axis.
        pub fn align_start(self) -> Self {
            self.align(opale_core::layout::AlignItems::Start)
        }

        /// Center children along the cross axis.
        pub fn align_center(self) -> Self {
            self.align(opale_core::layout::AlignItems::Center)
        }

        /// Align children to the end of the cross axis.
        pub fn align_end(self) -> Self {
            self.align(opale_core::layout::AlignItems::End)
        }

        /// Stretch children to fill the container's cross-axis extent.
        pub fn stretch(self) -> Self {
            self.align(opale_core::layout::AlignItems::Stretch)
        }
    };
}

pub(super) use impl_flex_align_shortcuts;

/// Declarative horizontal or vertical flex container with optional box styling.
///
/// When no box style or interaction handler is set, mounting creates only a
/// single flex node in the retained tree with zero wrapper overhead.
pub struct Flex {
    flex: CoreFlex,
    style: BoxStyle,
    children: Vec<AnyView>,
}

/// Create a horizontal `Row` container.
pub fn row() -> Flex {
    Flex {
        flex: CoreFlex::row(),
        style: BoxStyle::default(),
        children: Vec::new(),
    }
}

/// Create a vertical `Column` container.
pub fn column() -> Flex {
    Flex {
        flex: CoreFlex::column(),
        style: BoxStyle::default(),
        children: Vec::new(),
    }
}

impl Flex {
    /// Set spacing between consecutive children along the main axis.
    pub fn gap(mut self, gap: f64) -> Self {
        self.flex = self.flex.gap(gap);
        self
    }

    /// Set main-axis distribution (`justify-content`).
    pub fn justify(mut self, justify: Justify) -> Self {
        self.flex = self.flex.justify(justify);
        self
    }

    /// Set cross-axis alignment (`align-items`).
    pub fn align(mut self, align: AlignItems) -> Self {
        self.flex = self.flex.align(align);
        self
    }

    impl_flex_align_shortcuts!();

    /// Append a single child view to this flex container.
    pub fn child(mut self, child: impl View) -> Self {
        self.children.push(child.into_any());
        self
    }

    /// Append any iterable sequence of homogeneous child views (iterators, `Vec`, arrays, or `Option`).
    pub fn children<I, V>(mut self, children: I) -> Self
    where
        I: IntoIterator<Item = V>,
        V: View,
    {
        self.children
            .extend(children.into_iter().map(View::into_any));
        self
    }

    impl_box_style_methods!();
}

impl View for Flex {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let flex_node = cx.create_node(self.flex);
        let child_ids: Vec<NodeId> = self.children.into_iter().map(|c| c.mount(cx)).collect();
        cx.tree_mut().set_children(flex_node, child_ids);
        self.style.wrap_if_styled(cx, flex_node)
    }
}

/// Declarative overlay stack container with optional box styling.
pub struct Stack {
    stack: CoreStack,
    style: BoxStyle,
    children: Vec<AnyView>,
}

/// Create an overlay `Stack` container.
pub fn stack() -> Stack {
    Stack {
        stack: CoreStack::new(),
        style: BoxStyle::default(),
        children: Vec::new(),
    }
}

impl Stack {
    /// Set child alignment inside the stack bounds.
    pub fn align(mut self, alignment: Alignment) -> Self {
        self.stack = self.stack.align(alignment);
        self
    }

    /// Center children inside the stack bounds.
    pub fn align_center(self) -> Self {
        self.align(Alignment::CENTER)
    }

    /// Append an overlay child view to this stack.
    pub fn child(mut self, child: impl View) -> Self {
        self.children.push(child.into_any());
        self
    }

    /// Append any iterable sequence of overlay child views.
    pub fn children<I, V>(mut self, children: I) -> Self
    where
        I: IntoIterator<Item = V>,
        V: View,
    {
        self.children
            .extend(children.into_iter().map(View::into_any));
        self
    }

    impl_box_style_methods!();
}

impl View for Stack {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let stack_node = cx.create_node(self.stack);
        let child_ids: Vec<NodeId> = self.children.into_iter().map(|c| c.mount(cx)).collect();
        cx.tree_mut().set_children(stack_node, child_ids);
        self.style.wrap_if_styled(cx, stack_node)
    }
}

/// Create a flexible empty spacer claiming remaining main-axis space inside [`row()`] / [`column()`].
pub fn spacer() -> impl View {
    Empty.expanded(1.0)
}
