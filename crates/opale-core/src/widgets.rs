//! Built-in native layout containers and primitive paint widgets.

use std::any::Any;

use kurbo::{Point, Rect, RoundedRect, Size};
use opale_scene::Color;

use crate::{BoxConstraints, EdgeInsets, LayoutCx, PaintCx, Widget};

/// A background container that fills its bounds with `color` and passes tight
/// constraints to its children.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clear {
    color: Color,
}

impl Clear {
    /// Create a solid background fill widget.
    pub const fn new(color: Color) -> Self {
        Self { color }
    }

    /// The fill color.
    pub const fn color(self) -> Color {
        self.color
    }
}

impl Widget for Clear {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let size = bc.fill_or(Size::ZERO);
        let child_bc = BoxConstraints::tight(size);
        for child in cx.children() {
            cx.layout_child(child, child_bc);
            cx.place_child(child, Point::ZERO);
        }
        size
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let bounds = cx.bounds();
        cx.scene().fill_rect(bounds, self.color);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// A solid or rounded rectangle leaf/container widget.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rectangle {
    color: Color,
    corner_radius: f64,
    preferred_size: Option<Size>,
}

impl Rectangle {
    /// Create a rectangle filled with `color` and sharp corners.
    pub const fn new(color: Color) -> Self {
        Self {
            color,
            corner_radius: 0.0,
            preferred_size: None,
        }
    }

    /// Set the corner radius in logical pixels (negative values clamp to zero).
    pub fn with_corner_radius(mut self, radius: f64) -> Self {
        self.corner_radius = if radius.is_finite() {
            radius.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// Set an explicit preferred logical size (clamped into parent constraints).
    pub fn with_size(mut self, width: f64, height: f64) -> Self {
        self.preferred_size = Some(Size::new(width.max(0.0), height.max(0.0)));
        self
    }

    /// Update the fill color in place.
    pub fn set_color(&mut self, color: Color) {
        self.color = color;
    }

    /// The fill color.
    pub const fn color(self) -> Color {
        self.color
    }

    /// The corner radius in logical pixels.
    pub const fn corner_radius(self) -> f64 {
        self.corner_radius
    }
}

impl Widget for Rectangle {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let size = match self.preferred_size {
            Some(preferred) => bc.constrain(preferred),
            None => bc.fill_or(Size::ZERO),
        };
        let child_bc = BoxConstraints::loose(size);
        for child in cx.children() {
            cx.layout_child(child, child_bc);
            cx.place_child(child, Point::ZERO);
        }
        size
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let bounds = cx.bounds();
        if self.corner_radius > 0.0 {
            let rounded = RoundedRect::new(
                bounds.x0,
                bounds.y0,
                bounds.x1,
                bounds.y1,
                self.corner_radius,
            );
            cx.scene().fill_rounded_rect(rounded, self.color);
        } else {
            cx.scene().fill_rect(bounds, self.color);
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// A layout container that insets its child by [`EdgeInsets`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Padding {
    insets: EdgeInsets,
}

impl Padding {
    /// Create a padding container with explicit edge insets.
    pub const fn new(insets: EdgeInsets) -> Self {
        Self { insets }
    }

    /// Uniform padding on all four sides.
    pub fn all(value: f64) -> Self {
        Self::new(EdgeInsets::all(value))
    }

    /// Symmetric horizontal and vertical padding.
    pub fn symmetric(horizontal: f64, vertical: f64) -> Self {
        Self::new(EdgeInsets::symmetric(horizontal, vertical))
    }

    /// The active edge insets.
    pub const fn insets(self) -> EdgeInsets {
        self.insets
    }
}

impl Widget for Padding {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let child_bc = bc.deflate(self.insets);
        let mut content = Size::ZERO;
        for child in cx.children() {
            let child_size = cx.layout_child(child, child_bc);
            cx.place_child(child, Point::new(self.insets.left, self.insets.top));
            content.width = content.width.max(child_size.width);
            content.height = content.height.max(child_size.height);
        }
        bc.constrain(Size::new(
            content.width + self.insets.horizontal(),
            content.height + self.insets.vertical(),
        ))
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// A layout container enforcing an explicit width and/or height on its child.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SizedBox {
    width: Option<f64>,
    height: Option<f64>,
}

impl SizedBox {
    /// Create an unconstrained `SizedBox`.
    pub const fn new() -> Self {
        Self {
            width: None,
            height: None,
        }
    }

    /// Pin both width and height in logical pixels.
    pub fn exact(width: f64, height: f64) -> Self {
        Self::new().width(width).height(height)
    }

    /// Set a fixed logical width.
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(width.max(0.0));
        self
    }

    /// Set a fixed logical height.
    pub fn height(mut self, height: f64) -> Self {
        self.height = Some(height.max(0.0));
        self
    }
}

impl Widget for SizedBox {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let min_w = self
            .width
            .map_or(bc.min().width, |w| w.clamp(bc.min().width, bc.max().width));
        let max_w = self
            .width
            .map_or(bc.max().width, |w| w.clamp(bc.min().width, bc.max().width));
        let min_h = self.height.map_or(bc.min().height, |h| {
            h.clamp(bc.min().height, bc.max().height)
        });
        let max_h = self.height.map_or(bc.max().height, |h| {
            h.clamp(bc.min().height, bc.max().height)
        });

        let child_bc = BoxConstraints::new(Size::new(min_w, min_h), Size::new(max_w, max_h));
        let mut content = Size::new(min_w, min_h);
        for child in cx.children() {
            let size = cx.layout_child(child, child_bc);
            cx.place_child(child, Point::ZERO);
            content.width = content.width.max(size.width);
            content.height = content.height.max(size.height);
        }
        bc.constrain(content)
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Normalized 2D alignment coordinates in `0.0..=1.0` (`0.0` = start, `0.5` = center, `1.0` = end).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Alignment {
    /// Horizontal fraction in `0.0..=1.0`.
    pub x: f64,
    /// Vertical fraction in `0.0..=1.0`.
    pub y: f64,
}

impl Alignment {
    /// Top-left corner `(0.0, 0.0)`.
    pub const TOP_LEFT: Self = Self { x: 0.0, y: 0.0 };
    /// Top-center `(0.5, 0.0)`.
    pub const TOP_CENTER: Self = Self { x: 0.5, y: 0.0 };
    /// Top-right corner `(1.0, 0.0)`.
    pub const TOP_RIGHT: Self = Self { x: 1.0, y: 0.0 };
    /// Center-left `(0.0, 0.5)`.
    pub const CENTER_LEFT: Self = Self { x: 0.0, y: 0.5 };
    /// Center `(0.5, 0.5)`.
    pub const CENTER: Self = Self { x: 0.5, y: 0.5 };
    /// Center-right `(1.0, 0.5)`.
    pub const CENTER_RIGHT: Self = Self { x: 1.0, y: 0.5 };
    /// Bottom-left corner `(0.0, 1.0)`.
    pub const BOTTOM_LEFT: Self = Self { x: 0.0, y: 1.0 };
    /// Bottom-center `(0.5, 1.0)`.
    pub const BOTTOM_CENTER: Self = Self { x: 0.5, y: 1.0 };
    /// Bottom-right corner `(1.0, 1.0)`.
    pub const BOTTOM_RIGHT: Self = Self { x: 1.0, y: 1.0 };

    /// Create an alignment clamped to `0.0..=1.0`.
    pub fn new(x: f64, y: f64) -> Self {
        Self {
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
        }
    }

    /// Compute the top-left origin to place a `child` of size `child` inside `container`.
    pub fn position(self, container: Size, child: Size) -> Point {
        Point::new(
            (container.width - child.width).max(0.0) * self.x,
            (container.height - child.height).max(0.0) * self.y,
        )
    }
}

/// A layout container that positions its child inside available space using [`Alignment`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Align {
    alignment: Alignment,
}

impl Align {
    /// Create an alignment container.
    pub const fn new(alignment: Alignment) -> Self {
        Self { alignment }
    }

    /// Create a centered alignment container.
    pub const fn center() -> Self {
        Self::new(Alignment::CENTER)
    }
}

impl Widget for Align {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let child_bc = bc.loosen();
        let children = cx.children();
        let mut max_child = Size::ZERO;
        for &child in &children {
            let size = cx.layout_child(child, child_bc);
            max_child.width = max_child.width.max(size.width);
            max_child.height = max_child.height.max(size.height);
        }

        let container = bc.fill_or(max_child);
        for child in children {
            let size = cx.child_size(child);
            cx.place_child(child, self.alignment.position(container, size));
        }
        container
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// A wrapper widget that claims proportional remaining space inside a parent [`Flex`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Expanded {
    flex: f64,
}

impl Expanded {
    /// Create an expanded child with `flex` weight (clamped to positive, defaulting to `1.0`).
    pub fn new(flex: f64) -> Self {
        let flex = if flex.is_finite() && flex > 0.0 {
            flex
        } else {
            1.0
        };
        Self { flex }
    }
}

impl Default for Expanded {
    fn default() -> Self {
        Self { flex: 1.0 }
    }
}

impl Widget for Expanded {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let size = bc.fill_or(Size::ZERO);
        let child_bc = BoxConstraints::tight(size);
        for child in cx.children() {
            cx.layout_child(child, child_bc);
            cx.place_child(child, Point::ZERO);
        }
        size
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn flex_factor(&self) -> f64 {
        self.flex
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Primary layout axis for a [`Flex`] container.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    /// Lay children out left-to-right.
    #[default]
    Horizontal,
    /// Lay children out top-to-bottom.
    Vertical,
}

/// Distribution of free space along the main axis of a [`Flex`] container.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MainAxisAlignment {
    /// Pack children at the start of the main axis.
    #[default]
    Start,
    /// Center children along the main axis.
    Center,
    /// Pack children at the end of the main axis.
    End,
    /// Distribute free space evenly between children.
    SpaceBetween,
    /// Distribute free space evenly before, between, and after children.
    SpaceEvenly,
}

/// Alignment of children along the cross axis of a [`Flex`] container.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CrossAxisAlignment {
    /// Align children to the start of the cross axis.
    #[default]
    Start,
    /// Center children along the cross axis.
    Center,
    /// Align children to the end of the cross axis.
    End,
    /// Force children to fill the container's cross-axis extent.
    Stretch,
}

/// A native 1D linear layout container (`Row` / `Column`) supporting [`Expanded`] children.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flex {
    axis: Axis,
    gap: f64,
    main_alignment: MainAxisAlignment,
    cross_alignment: CrossAxisAlignment,
}

impl Flex {
    /// Create a horizontal flex container (`Row`).
    pub const fn row() -> Self {
        Self {
            axis: Axis::Horizontal,
            gap: 0.0,
            main_alignment: MainAxisAlignment::Start,
            cross_alignment: CrossAxisAlignment::Start,
        }
    }

    /// Create a vertical flex container (`Column`).
    pub const fn column() -> Self {
        Self {
            axis: Axis::Vertical,
            gap: 0.0,
            main_alignment: MainAxisAlignment::Start,
            cross_alignment: CrossAxisAlignment::Start,
        }
    }

    /// Set spacing between consecutive children along the main axis.
    pub fn gap(mut self, gap: f64) -> Self {
        self.gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };
        self
    }

    /// Set main-axis alignment.
    pub const fn main_axis_alignment(mut self, alignment: MainAxisAlignment) -> Self {
        self.main_alignment = alignment;
        self
    }

    /// Set cross-axis alignment.
    pub const fn cross_axis_alignment(mut self, alignment: CrossAxisAlignment) -> Self {
        self.cross_alignment = alignment;
        self
    }

    fn main_of(&self, size: Size) -> f64 {
        match self.axis {
            Axis::Horizontal => size.width,
            Axis::Vertical => size.height,
        }
    }

    fn cross_of(&self, size: Size) -> f64 {
        match self.axis {
            Axis::Horizontal => size.height,
            Axis::Vertical => size.width,
        }
    }

    fn size_from(&self, main: f64, cross: f64) -> Size {
        match self.axis {
            Axis::Horizontal => Size::new(main, cross),
            Axis::Vertical => Size::new(cross, main),
        }
    }

    fn point_from(&self, main: f64, cross: f64) -> Point {
        match self.axis {
            Axis::Horizontal => Point::new(main, cross),
            Axis::Vertical => Point::new(cross, main),
        }
    }
}

impl Widget for Flex {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let children = cx.children();
        if children.is_empty() {
            return bc.constrain(Size::ZERO);
        }

        let max_main = self.main_of(bc.max());
        let max_cross = self.cross_of(bc.max());
        let total_gap = self.gap * (children.len().saturating_sub(1) as f64);

        let stretch = self.cross_alignment == CrossAxisAlignment::Stretch && max_cross.is_finite();
        let min_cross = if stretch { max_cross } else { 0.0 };

        let mut total_flex = 0.0;
        let mut used_main = 0.0;
        let mut max_child_cross: f64 = 0.0;

        // 第一遍: 先测量所有固定 (非 flex) 子节点.
        for &child in &children {
            let flex = cx.child_flex(child);
            if flex > 0.0 {
                total_flex += flex;
                continue;
            }
            let child_bc = BoxConstraints::new(
                self.size_from(0.0, min_cross),
                self.size_from(f64::INFINITY, max_cross),
            );
            let size = cx.layout_child(child, child_bc);
            used_main += self.main_of(size);
            max_child_cross = max_child_cross.max(self.cross_of(size));
        }

        // 第二遍: 按 flex 权重瓜分剩余主轴空间.
        if total_flex > 0.0 {
            let remaining = if max_main.is_finite() {
                (max_main - used_main - total_gap).max(0.0)
            } else {
                0.0
            };

            for &child in &children {
                let flex = cx.child_flex(child);
                if flex <= 0.0 {
                    continue;
                }
                let share = remaining * (flex / total_flex);
                let child_bc = BoxConstraints::new(
                    self.size_from(share, min_cross),
                    self.size_from(share, max_cross),
                );
                let size = cx.layout_child(child, child_bc);
                used_main += self.main_of(size);
                max_child_cross = max_child_cross.max(self.cross_of(size));
            }
        }

        let intrinsic_main = used_main + total_gap;
        let final_main = if total_flex > 0.0 && max_main.is_finite() {
            max_main
        } else {
            intrinsic_main
        };
        let final_cross = if stretch { max_cross } else { max_child_cross };
        let container_size = bc.constrain(self.size_from(final_main, final_cross));

        let actual_main = self.main_of(container_size);
        let actual_cross = self.cross_of(container_size);
        let free_space = (actual_main - used_main - total_gap).max(0.0);

        let (mut cursor_main, between_extra) = match self.main_alignment {
            MainAxisAlignment::Start => (0.0, 0.0),
            MainAxisAlignment::Center => (free_space * 0.5, 0.0),
            MainAxisAlignment::End => (free_space, 0.0),
            MainAxisAlignment::SpaceBetween => {
                if children.len() > 1 {
                    (0.0, free_space / ((children.len() - 1) as f64))
                } else {
                    (0.0, 0.0)
                }
            }
            MainAxisAlignment::SpaceEvenly => {
                let step = free_space / ((children.len() + 1) as f64);
                (step, step)
            }
        };

        for child in children {
            let size = cx.child_size(child);
            let child_cross = self.cross_of(size);
            let cross_pos = match self.cross_alignment {
                CrossAxisAlignment::Start | CrossAxisAlignment::Stretch => 0.0,
                CrossAxisAlignment::Center => (actual_cross - child_cross).max(0.0) * 0.5,
                CrossAxisAlignment::End => (actual_cross - child_cross).max(0.0),
            };

            cx.place_child(child, self.point_from(cursor_main, cross_pos));
            cursor_main += self.main_of(size) + self.gap + between_extra;
        }

        container_size
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// An overlay layout container that stacks children on top of one another.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stack {
    alignment: Alignment,
}

impl Stack {
    /// Create a stack aligned to the top-left corner by default.
    pub const fn new() -> Self {
        Self {
            alignment: Alignment::TOP_LEFT,
        }
    }

    /// Set how smaller children are aligned inside the stack bounds.
    pub const fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }
}

impl Widget for Stack {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let child_bc = bc.loosen();
        let children = cx.children();
        let mut max_size = Size::ZERO;
        for &child in &children {
            let size = cx.layout_child(child, child_bc);
            max_size.width = max_size.width.max(size.width);
            max_size.height = max_size.height.max(size.height);
        }

        let container = bc.constrain(max_size);
        for child in children {
            let size = cx.child_size(child);
            cx.place_child(child, self.alignment.position(container, size));
        }
        container
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// A container that clips both painting and pointer hit-testing to its laid-out bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clip;

impl Clip {
    /// Create a bounds-clipping container.
    pub const fn new() -> Self {
        Self
    }
}

impl Widget for Clip {
    fn clip_rect(&self, bounds: Rect) -> Option<Rect> {
        Some(bounds)
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use kurbo::Rect;
    use opale_scene::{DrawOp, Scene};

    use super::*;
    use crate::{DirtyFlags, PhysicalSize, UiTree, Viewport};

    fn viewport(w: u32, h: u32) -> Viewport {
        Viewport::new(PhysicalSize::new(w, h), 1.0)
    }

    #[test]
    fn clear_padding_and_rounded_rectangle_layout_and_paint() {
        let mut tree = UiTree::new(Clear::new(Color::from_rgb8(30, 30, 46)));
        let padded = tree
            .add_child(tree.root_id(), Padding::all(32.0))
            .expect("root exists");
        let rect = tree
            .add_child(
                padded,
                Rectangle::new(Color::from_rgb8(137, 180, 250)).with_corner_radius(16.0),
            )
            .expect("padded exists");

        tree.layout(viewport(200, 100));

        assert_eq!(tree.root_rect(), Rect::new(0.0, 0.0, 200.0, 100.0));
        assert_eq!(tree.rect(rect), Some(Rect::new(32.0, 32.0, 168.0, 68.0)));

        let mut scene = Scene::new();
        tree.paint(&mut scene);
        // 根节点以 SceneFragment 形式录制: 递归扁平检查包含 FillRect 与 FillRoundedRect.
        fn collect_ops<'a>(ops: &'a [DrawOp], out: &mut Vec<&'a DrawOp>) {
            for op in ops {
                match op {
                    DrawOp::IncludeFragment { fragment, .. } => collect_ops(fragment.ops(), out),
                    other => out.push(other),
                }
            }
        }
        let mut flat = Vec::new();
        collect_ops(scene.ops(), &mut flat);
        assert!(matches!(
            flat.as_slice(),
            [DrawOp::FillRect { .. }, DrawOp::FillRoundedRect { .. }]
        ));
    }

    #[test]
    fn flex_row_distributes_fixed_gap_and_expanded_children() {
        let mut tree = UiTree::new(
            Flex::row()
                .gap(10.0)
                .cross_axis_alignment(CrossAxisAlignment::Stretch),
        );
        let root = tree.root_id();

        let left = tree
            .add_child(root, SizedBox::exact(40.0, 20.0))
            .expect("root exists");
        let mid_exp = tree
            .add_child(root, Expanded::new(1.0))
            .expect("root exists");
        let mid = tree
            .add_child(mid_exp, Rectangle::new(Color::WHITE))
            .expect("expanded exists");
        let right_exp = tree
            .add_child(root, Expanded::new(2.0))
            .expect("root exists");
        let right = tree
            .add_child(right_exp, Rectangle::new(Color::BLACK))
            .expect("expanded exists");

        // 总宽 300: 固定 40 + 2 个 gap(20) = 60, 剩余 240 按 1:2 分为 80 和 160.
        tree.layout(viewport(300, 100));

        assert_eq!(
            tree.rect(left),
            Some(Rect::from_origin_size((0.0, 0.0), (40.0, 100.0)))
        );
        assert_eq!(
            tree.rect(mid),
            Some(Rect::from_origin_size((50.0, 0.0), (80.0, 100.0)))
        );
        assert_eq!(
            tree.rect(right),
            Some(Rect::from_origin_size((140.0, 0.0), (160.0, 100.0)))
        );
    }

    #[test]
    fn flex_column_respects_main_and_cross_alignment() {
        let mut tree = UiTree::new(
            Flex::column()
                .main_axis_alignment(MainAxisAlignment::SpaceBetween)
                .cross_axis_alignment(CrossAxisAlignment::Center),
        );
        let root = tree.root_id();
        let top = tree
            .add_child(root, Rectangle::new(Color::WHITE).with_size(60.0, 20.0))
            .expect("root exists");
        let bottom = tree
            .add_child(root, Rectangle::new(Color::BLACK).with_size(100.0, 30.0))
            .expect("root exists");

        tree.layout(viewport(200, 100));

        assert_eq!(
            tree.rect(top),
            Some(Rect::from_origin_size((70.0, 0.0), (60.0, 20.0)))
        );
        assert_eq!(
            tree.rect(bottom),
            Some(Rect::from_origin_size((50.0, 70.0), (100.0, 30.0)))
        );
    }

    #[test]
    fn align_and_stack_position_children_in_container_bounds() {
        let mut tree = UiTree::new(Stack::new().alignment(Alignment::CENTER));
        let root = tree.root_id();
        let bg = tree
            .add_child(root, Rectangle::new(Color::BLACK).with_size(200.0, 100.0))
            .expect("root exists");
        let badge = tree
            .add_child(root, Rectangle::new(Color::WHITE).with_size(40.0, 20.0))
            .expect("root exists");

        tree.layout(viewport(200, 100));

        assert_eq!(tree.rect(bg), Some(Rect::new(0.0, 0.0, 200.0, 100.0)));
        assert_eq!(tree.rect(badge), Some(Rect::new(80.0, 40.0, 120.0, 60.0)));

        let mut align_tree = UiTree::new(Align::new(Alignment::BOTTOM_RIGHT));
        let leaf = align_tree
            .add_child(
                align_tree.root_id(),
                Rectangle::new(Color::WHITE).with_size(30.0, 10.0),
            )
            .expect("root exists");
        align_tree.layout(viewport(100, 50));
        assert_eq!(
            align_tree.rect(leaf),
            Some(Rect::new(70.0, 40.0, 100.0, 50.0))
        );
    }

    #[test]
    fn incremental_layout_cache_skips_clean_subtrees() {
        struct CountingLeaf {
            size: Size,
            calls: Rc<Cell<usize>>,
        }

        impl Widget for CountingLeaf {
            fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
                self.calls.set(self.calls.get() + 1);
                bc.constrain(self.size)
            }
        }

        let left_calls = Rc::new(Cell::new(0));
        let right_calls = Rc::new(Cell::new(0));

        let mut tree = UiTree::new(Flex::row());
        let left = tree
            .add_child(
                tree.root_id(),
                CountingLeaf {
                    size: Size::new(50.0, 20.0),
                    calls: Rc::clone(&left_calls),
                },
            )
            .expect("root exists");
        let _right = tree
            .add_child(
                tree.root_id(),
                CountingLeaf {
                    size: Size::new(60.0, 20.0),
                    calls: Rc::clone(&right_calls),
                },
            )
            .expect("root exists");

        // 首次布局两侧各计算一次.
        tree.layout(viewport(200, 100));
        assert_eq!(left_calls.get(), 1);
        assert_eq!(right_calls.get(), 1);

        // 视口不变且无脏位, 整棵树缓存命中.
        tree.layout(viewport(200, 100));
        assert_eq!(left_calls.get(), 1);
        assert_eq!(right_calls.get(), 1);

        // 仅标记左侧脏: 左侧重算, 右侧仍命中缓存跳过.
        tree.mark_dirty(left, DirtyFlags::LAYOUT);
        tree.layout(viewport(200, 100));
        assert_eq!(left_calls.get(), 2);
        assert_eq!(right_calls.get(), 1);

        // 仅标记左侧 PAINT 脏: 不触发任何布局重算.
        tree.mark_dirty(left, DirtyFlags::PAINT);
        tree.layout(viewport(200, 100));
        assert_eq!(left_calls.get(), 2);
        assert_eq!(right_calls.get(), 1);
    }

    #[test]
    fn remove_subtree_frees_descendants_and_dirties_parent() {
        let mut tree = UiTree::new(Stack::new());
        let root = tree.root_id();
        let branch = tree
            .add_child(root, Padding::all(8.0))
            .expect("root exists");
        let leaf = tree
            .add_child(branch, Rectangle::new(Color::WHITE))
            .expect("branch exists");

        assert_eq!(tree.len(), 3);
        tree.layout(viewport(100, 100));
        assert!(
            !tree
                .dirty_flags(root)
                .expect("root alive")
                .intersects(DirtyFlags::LAYOUT)
        );

        assert!(!tree.remove_subtree(root));
        assert!(tree.remove_subtree(branch));
        assert_eq!(tree.len(), 1);
        assert!(!tree.contains(branch));
        assert!(!tree.contains(leaf));
        assert!(
            tree.dirty_flags(root)
                .expect("root alive")
                .contains(DirtyFlags::LAYOUT | DirtyFlags::PAINT)
        );
    }
}
