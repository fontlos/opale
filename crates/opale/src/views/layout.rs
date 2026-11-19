//! Declarative layout container views (`row`, `column`, `stack`, and single-child wrappers).

use opale_core::{
    Align, Alignment, Clip, CrossAxisAlignment, EdgeInsets, Expanded, Flex, MainAxisAlignment,
    NodeId, Padding, SizedBox, Stack, Widget,
};

use crate::view::{EmptyView, MountCx, View, ViewSequence};

/// Declarative horizontal or vertical [`Flex`] view builder.
pub struct FlexView<S> {
    flex: Flex,
    children: S,
}

/// Create a horizontal `Row` view.
pub fn row<S: ViewSequence>(children: S) -> FlexView<S> {
    FlexView {
        flex: Flex::row(),
        children,
    }
}

/// Create a vertical `Column` view.
pub fn column<S: ViewSequence>(children: S) -> FlexView<S> {
    FlexView {
        flex: Flex::column(),
        children,
    }
}

impl<S: ViewSequence> FlexView<S> {
    /// Set spacing between consecutive children along the main axis.
    pub fn gap(mut self, gap: f64) -> Self {
        self.flex = self.flex.gap(gap);
        self
    }

    /// Set main-axis alignment.
    pub fn main_axis_alignment(mut self, alignment: MainAxisAlignment) -> Self {
        self.flex = self.flex.main_axis_alignment(alignment);
        self
    }

    /// Set cross-axis alignment.
    pub fn cross_axis_alignment(mut self, alignment: CrossAxisAlignment) -> Self {
        self.flex = self.flex.cross_axis_alignment(alignment);
        self
    }
}

impl<S: ViewSequence> View for FlexView<S> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let node = cx.create_node(self.flex);
        let child_ids = self.children.mount_all(cx);
        cx.tree_mut().set_children(node, child_ids);
        node
    }
}

/// Declarative overlay [`Stack`] view builder.
pub struct StackView<S> {
    stack: Stack,
    children: S,
}

/// Create an overlay `Stack` view.
pub fn stack<S: ViewSequence>(children: S) -> StackView<S> {
    StackView {
        stack: Stack::new(),
        children,
    }
}

impl<S: ViewSequence> StackView<S> {
    /// Set child alignment inside the stack bounds.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.stack = self.stack.alignment(alignment);
        self
    }
}

impl<S: ViewSequence> View for StackView<S> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let node = cx.create_node(self.stack);
        let child_ids = self.children.mount_all(cx);
        cx.tree_mut().set_children(node, child_ids);
        node
    }
}

/// Wrap `child` in a [`Padding`] view.
pub fn padding<V: View>(insets: EdgeInsets, child: V) -> impl View {
    WrapperView {
        widget: Padding::new(insets),
        child,
    }
}

/// Wrap `child` in a fixed-size [`SizedBox`] view.
pub fn sized_box<V: View>(width: f64, height: f64, child: V) -> impl View {
    WrapperView {
        widget: SizedBox::exact(width, height),
        child,
    }
}

/// Wrap `child` in an [`Align`] view.
pub fn align<V: View>(alignment: Alignment, child: V) -> impl View {
    WrapperView {
        widget: Align::new(alignment),
        child,
    }
}

/// Wrap `child` in an [`Expanded`] view for proportional sizing inside [`row`] / [`column`].
pub fn expanded<V: View>(flex: f64, child: V) -> impl View {
    WrapperView {
        widget: Expanded::new(flex),
        child,
    }
}

/// Create a flexible empty spacer claiming remaining main-axis space inside [`row`] / [`column`].
pub fn spacer() -> impl View {
    expanded(1.0, EmptyView)
}

/// Wrap `child` in a bounds-clipping [`Clip`] view.
pub fn clip<V: View>(child: V) -> impl View {
    WrapperView {
        widget: Clip::new(),
        child,
    }
}

struct WrapperView<W, V> {
    widget: W,
    child: V,
}

impl<W: Widget + 'static, V: View> View for WrapperView<W, V> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let node = cx.create_node(self.widget);
        let child_id = self.child.mount(cx);
        cx.tree_mut().set_children(node, vec![child_id]);
        node
    }
}
