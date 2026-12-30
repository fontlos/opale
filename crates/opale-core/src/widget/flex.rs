//! Linear 1D flex layout container (`Flex`) and proportional `Expanded` wrapper.

use std::any::Any;

use kurbo::{Point, Rect, Size};

use crate::layout::BoxConstraints;
use crate::widget::{LayoutCx, Widget};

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
        // Flex 已将主轴钳紧到分配份额, 交叉轴保留父级约束 (可能是无界 inf),
        // 原样透传 bc 避免交叉轴无界时把子控件高度/宽度错误压扁为 0.
        let mut max_size = Size::ZERO;
        for idx in 0..cx.child_count() {
            if let Some(child) = cx.child_at(idx) {
                let size = cx.layout_child(child, bc);
                cx.place_child(child, Point::ZERO);
                max_size.width = max_size.width.max(size.width);
                max_size.height = max_size.height.max(size.height);
            }
        }
        bc.constrain(max_size)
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
pub enum Justify {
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
pub enum AlignItems {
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
    justify: Justify,
    align: AlignItems,
}

impl Flex {
    /// Create a horizontal flex container (`Row`).
    pub const fn row() -> Self {
        Self {
            axis: Axis::Horizontal,
            gap: 0.0,
            justify: Justify::Start,
            align: AlignItems::Start,
        }
    }

    /// Create a vertical flex container (`Column`).
    pub const fn column() -> Self {
        Self {
            axis: Axis::Vertical,
            gap: 0.0,
            justify: Justify::Start,
            align: AlignItems::Start,
        }
    }

    /// Set spacing between consecutive children along the main axis.
    pub fn gap(mut self, gap: f64) -> Self {
        self.gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };
        self
    }

    /// Set main-axis distribution (`justify-content`).
    pub const fn justify(mut self, justify: Justify) -> Self {
        self.justify = justify;
        self
    }

    /// Set cross-axis alignment (`align-items`).
    pub const fn align(mut self, align: AlignItems) -> Self {
        self.align = align;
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

        let stretch = self.align == AlignItems::Stretch && max_cross.is_finite();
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

        let (mut cursor_main, between_extra) = match self.justify {
            Justify::Start => (0.0, 0.0),
            Justify::Center => (free_space * 0.5, 0.0),
            Justify::End => (free_space, 0.0),
            Justify::SpaceBetween => {
                if children.len() > 1 {
                    (0.0, free_space / ((children.len() - 1) as f64))
                } else {
                    (0.0, 0.0)
                }
            }
            Justify::SpaceEvenly => {
                let step = free_space / ((children.len() + 1) as f64);
                (step, step)
            }
        };

        for child in children {
            let size = cx.child_size(child);
            let child_cross = self.cross_of(size);
            let cross_pos = match self.align {
                AlignItems::Start | AlignItems::Stretch => 0.0,
                AlignItems::Center => (actual_cross - child_cross).max(0.0) * 0.5,
                AlignItems::End => (actual_cross - child_cross).max(0.0),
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
