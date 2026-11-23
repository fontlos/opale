//! Declarative layout containers (`row`, `column`, `stack`, and `spacer`) with shared box styling.

use opale_core::{AlignItems, Alignment, Flex, Justify, NodeId, Stack};

use super::container::{BoxStyle, impl_box_style_methods};
use super::ext::ViewExt;
use crate::mount::{AnyView, EmptyView, MountCx, View, ViewSequence};

type SequenceMounter = Box<dyn FnOnce(&mut MountCx<'_>) -> Vec<NodeId>>;

enum ChildEntry {
    Single(AnyView),
    Sequence(SequenceMounter),
}

fn mount_child_entries(entries: Vec<ChildEntry>, cx: &mut MountCx<'_>) -> Vec<NodeId> {
    let mut ids = Vec::with_capacity(entries.len());
    for entry in entries {
        match entry {
            ChildEntry::Single(view) => ids.push(view.mount(cx)),
            ChildEntry::Sequence(mount_seq) => ids.extend(mount_seq(cx)),
        }
    }
    ids
}

/// Declarative horizontal or vertical [`Flex`] container with optional box styling.
///
/// When no box style or interaction handler is set, mounting creates only a
/// single [`Flex`] node in the retained tree with zero wrapper overhead.
pub struct FlexView {
    flex: Flex,
    style: BoxStyle,
    children: Vec<ChildEntry>,
}

/// Create a horizontal `Row` container (`Flex::row`).
pub fn row() -> FlexView {
    FlexView {
        flex: Flex::row(),
        style: BoxStyle::default(),
        children: Vec::new(),
    }
}

/// Create a vertical `Column` container (`Flex::column`).
pub fn column() -> FlexView {
    FlexView {
        flex: Flex::column(),
        style: BoxStyle::default(),
        children: Vec::new(),
    }
}

impl FlexView {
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

    /// Pack children at the start of the main axis.
    pub fn justify_start(self) -> Self {
        self.justify(Justify::Start)
    }

    /// Center children along the main axis.
    pub fn justify_center(self) -> Self {
        self.justify(Justify::Center)
    }

    /// Pack children at the end of the main axis.
    pub fn justify_end(self) -> Self {
        self.justify(Justify::End)
    }

    /// Distribute free space evenly between children along the main axis.
    pub fn justify_between(self) -> Self {
        self.justify(Justify::SpaceBetween)
    }

    /// Distribute free space evenly before, between, and after children along the main axis.
    pub fn justify_evenly(self) -> Self {
        self.justify(Justify::SpaceEvenly)
    }

    /// Set cross-axis alignment (`align-items`).
    pub fn align(mut self, align: AlignItems) -> Self {
        self.flex = self.flex.align(align);
        self
    }

    /// Align children to the start of the cross axis.
    pub fn align_start(self) -> Self {
        self.align(AlignItems::Start)
    }

    /// Center children along the cross axis.
    pub fn align_center(self) -> Self {
        self.align(AlignItems::Center)
    }

    /// Align children to the end of the cross axis.
    pub fn align_end(self) -> Self {
        self.align(AlignItems::End)
    }

    /// Stretch children to fill the container's cross-axis extent.
    pub fn stretch(self) -> Self {
        self.align(AlignItems::Stretch)
    }

    /// Append a single child view to this flex container.
    pub fn child(mut self, child: impl View) -> Self {
        self.children.push(ChildEntry::Single(child.into_any()));
        self
    }

    /// Append a sequence of child views (tuple, array, or `Vec`) to this flex container.
    pub fn children(mut self, children: impl ViewSequence) -> Self {
        self.children.push(ChildEntry::Sequence(Box::new(move |cx| {
            children.mount_all(cx)
        })));
        self
    }

    impl_box_style_methods!();
}

impl View for FlexView {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let flex_node = cx.create_node(self.flex);
        let child_ids = mount_child_entries(self.children, cx);
        cx.tree_mut().set_children(flex_node, child_ids);
        self.style.wrap_if_styled(cx, flex_node)
    }
}

/// Declarative overlay [`Stack`] container with optional box styling.
pub struct StackView {
    stack: Stack,
    style: BoxStyle,
    children: Vec<ChildEntry>,
}

/// Create an overlay `Stack` container.
pub fn stack() -> StackView {
    StackView {
        stack: Stack::new(),
        style: BoxStyle::default(),
        children: Vec::new(),
    }
}

impl StackView {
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
        self.children.push(ChildEntry::Single(child.into_any()));
        self
    }

    /// Append a sequence of overlay child views to this stack.
    pub fn children(mut self, children: impl ViewSequence) -> Self {
        self.children.push(ChildEntry::Sequence(Box::new(move |cx| {
            children.mount_all(cx)
        })));
        self
    }

    impl_box_style_methods!();
}

impl View for StackView {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let stack_node = cx.create_node(self.stack);
        let child_ids = mount_child_entries(self.children, cx);
        cx.tree_mut().set_children(stack_node, child_ids);
        self.style.wrap_if_styled(cx, stack_node)
    }
}

/// Create a flexible empty spacer claiming remaining main-axis space inside [`row()`] / [`column()`].
pub fn spacer() -> impl View {
    EmptyView.expanded(1.0)
}
