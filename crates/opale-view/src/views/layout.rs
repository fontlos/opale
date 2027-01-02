//! Declarative layout containers (`row`, `column`, `stack`, and `spacer`) and the
//! shared [`FlexLayout`] trait.

use opale_core::NodeId;
use opale_core::layout::{AlignItems, Alignment, Axis, Justify};
use opale_core::widget::{Flex as CoreFlex, Stack as CoreStack, Wrap as CoreWrap};

use super::ext::ViewExt;
use super::styled::{BoxStyle, Interactive, Styled};
use crate::mount::{AnyView, Empty, MountCx, View};

/// Opaque flex layout configuration backing [`Flex`] and [`ForEach`](super::ForEach).
#[doc(hidden)]
pub struct FlexStyle(CoreFlex);

impl FlexStyle {
    pub(crate) const fn row() -> Self {
        Self(CoreFlex::row())
    }

    pub(crate) const fn column() -> Self {
        Self(CoreFlex::column())
    }

    pub(crate) fn set_horizontal(&mut self) {
        self.0 = self.0.axis(Axis::Horizontal);
    }

    pub(crate) fn set_gap(&mut self, gap: f64) {
        self.0 = self.0.gap(gap);
    }

    pub(crate) fn set_justify(&mut self, justify: Justify) {
        self.0 = self.0.justify(justify);
    }

    pub(crate) fn set_align(&mut self, align: AlignItems) {
        self.0 = self.0.align(align);
    }

    pub(crate) const fn into_widget(self) -> CoreFlex {
        self.0
    }
}

/// Shared 1D flex distribution and alignment methods for [`Flex`] and [`ForEach`](super::ForEach).
pub trait FlexLayout: Sized {
    /// Internal hook exposing this container's [`FlexStyle`].
    #[doc(hidden)]
    fn flex_style_mut(&mut self) -> &mut FlexStyle;

    /// Set spacing between consecutive children along the main axis.
    fn gap(mut self, gap: f64) -> Self {
        self.flex_style_mut().set_gap(gap);
        self
    }

    /// Set main-axis distribution (`justify-content`).
    fn justify(mut self, justify: Justify) -> Self {
        self.flex_style_mut().set_justify(justify);
        self
    }

    /// Set cross-axis alignment (`align-items`).
    fn align(mut self, align: AlignItems) -> Self {
        self.flex_style_mut().set_align(align);
        self
    }

    /// Pack children at the start of the main axis.
    fn justify_start(self) -> Self {
        self.justify(Justify::Start)
    }

    /// Center children along the main axis.
    fn justify_center(self) -> Self {
        self.justify(Justify::Center)
    }

    /// Pack children at the end of the main axis.
    fn justify_end(self) -> Self {
        self.justify(Justify::End)
    }

    /// Distribute free space evenly between children along the main axis.
    fn justify_between(self) -> Self {
        self.justify(Justify::SpaceBetween)
    }

    /// Distribute free space evenly before, between, and after children along the main axis.
    fn justify_evenly(self) -> Self {
        self.justify(Justify::SpaceEvenly)
    }

    /// Align children to the start of the cross axis.
    fn align_start(self) -> Self {
        self.align(AlignItems::Start)
    }

    /// Center children along the cross axis.
    fn align_center(self) -> Self {
        self.align(AlignItems::Center)
    }

    /// Align children to the end of the cross axis.
    fn align_end(self) -> Self {
        self.align(AlignItems::End)
    }

    /// Stretch children to fill the container's cross-axis extent.
    fn stretch(self) -> Self {
        self.align(AlignItems::Stretch)
    }
}

/// Declarative horizontal or vertical flex container with optional box styling.
///
/// When no box style or interaction handler is set, mounting creates only a
/// single flex node in the retained tree with zero wrapper overhead.
pub struct Flex {
    flex: FlexStyle,
    style: BoxStyle,
    children: Vec<AnyView>,
}

/// Create a horizontal `Row` container.
pub fn row() -> Flex {
    Flex {
        flex: FlexStyle::row(),
        style: BoxStyle::default(),
        children: Vec::new(),
    }
}

/// Create a vertical `Column` container.
pub fn column() -> Flex {
    Flex {
        flex: FlexStyle::column(),
        style: BoxStyle::default(),
        children: Vec::new(),
    }
}

impl Flex {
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
}

impl FlexLayout for Flex {
    fn flex_style_mut(&mut self) -> &mut FlexStyle {
        &mut self.flex
    }
}

impl Styled for Flex {
    fn box_style_mut(&mut self) -> &mut BoxStyle {
        &mut self.style
    }
}

impl Interactive for Flex {}

impl View for Flex {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let flex_node = cx.create_node(self.flex.into_widget());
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
}

impl Styled for Stack {
    fn box_style_mut(&mut self) -> &mut BoxStyle {
        &mut self.style
    }
}

impl Interactive for Stack {}

impl View for Stack {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let stack_node = cx.create_node(self.stack);
        let child_ids: Vec<NodeId> = self.children.into_iter().map(|c| c.mount(cx)).collect();
        cx.tree_mut().set_children(stack_node, child_ids);
        self.style.wrap_if_styled(cx, stack_node)
    }
}

/// A declarative flow-wrapping container laying out children left-to-right and
/// wrapping onto additional runs when available width is exceeded.
///
/// Unstyled wrap containers mount directly as a single `opale-core` `Wrap` node
/// with zero extra wrapper overhead.
pub struct Wrap {
    wrap: CoreWrap,
    style: BoxStyle,
    children: Vec<AnyView>,
}

/// Create a flow-wrapping [`Wrap`] container.
pub fn wrap() -> Wrap {
    Wrap {
        wrap: CoreWrap::new(),
        style: BoxStyle::default(),
        children: Vec::new(),
    }
}

impl Wrap {
    /// Set horizontal spacing between adjacent items in the same run.
    pub fn gap(mut self, gap: f64) -> Self {
        self.wrap = self.wrap.gap(gap);
        self
    }

    /// Set vertical spacing between consecutive wrapped runs.
    pub fn run_gap(mut self, run_gap: f64) -> Self {
        self.wrap = self.wrap.run_gap(run_gap);
        self
    }

    /// Set both horizontal item spacing and vertical run spacing to `spacing`.
    pub fn spacing(self, spacing: f64) -> Self {
        self.gap(spacing).run_gap(spacing)
    }

    /// Set vertical alignment of items within each run.
    pub fn align(mut self, align: AlignItems) -> Self {
        self.wrap = self.wrap.align(align);
        self
    }

    /// Align items to the top of each run.
    pub fn align_start(self) -> Self {
        self.align(AlignItems::Start)
    }

    /// Center items vertically within each run.
    pub fn align_center(self) -> Self {
        self.align(AlignItems::Center)
    }

    /// Align items to the bottom of each run.
    pub fn align_end(self) -> Self {
        self.align(AlignItems::End)
    }

    /// Append a child view to this wrap container.
    pub fn child(mut self, child: impl View) -> Self {
        self.children.push(child.into_any());
        self
    }

    /// Append any iterable sequence of child views.
    pub fn children<I, V>(mut self, children: I) -> Self
    where
        I: IntoIterator<Item = V>,
        V: View,
    {
        self.children
            .extend(children.into_iter().map(View::into_any));
        self
    }
}

impl Styled for Wrap {
    fn box_style_mut(&mut self) -> &mut BoxStyle {
        &mut self.style
    }
}

impl Interactive for Wrap {}

impl View for Wrap {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let wrap_node = cx.create_node(self.wrap);
        let child_ids: Vec<NodeId> = self.children.into_iter().map(|c| c.mount(cx)).collect();
        cx.tree_mut().set_children(wrap_node, child_ids);
        self.style.wrap_if_styled(cx, wrap_node)
    }
}

/// Create a flexible empty spacer claiming remaining main-axis space inside [`row()`] / [`column()`].
pub fn spacer() -> impl View {
    Empty.expanded(1.0)
}
