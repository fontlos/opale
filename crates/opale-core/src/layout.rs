//! Style vocabulary for the private taffy layout engine.

// 这里只暴露布局需要的语义类型; taffy 的类型不会出现在公开 API 中.
// 百分比使用 0.0..=1.0, 与 taffy 内部表示一致.

use taffy::{
    AvailableSpace, Dimension as TaffyDimension, FlexDirection as TaffyFlexDirection,
    LengthPercentage, Style,
};

/// A width or height value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dimension {
    /// Let the layout engine decide from content and context.
    Auto,
    /// A fixed logical-pixel length.
    Length(f64),
    /// A fraction of the parent's size, in `0.0..=1.0`.
    Percent(f64),
}

impl Dimension {
    /// Use the layout engine's automatic sizing.
    pub const fn auto() -> Self {
        Self::Auto
    }

    /// Use a fixed logical-pixel length.
    pub const fn length(value: f64) -> Self {
        Self::Length(value)
    }

    /// Use a fraction of the parent's size.
    pub const fn percent(value: f64) -> Self {
        Self::Percent(value)
    }
}

impl From<Dimension> for TaffyDimension {
    fn from(value: Dimension) -> Self {
        match value {
            Dimension::Auto => TaffyDimension::auto(),
            Dimension::Length(length) => TaffyDimension::length(length as f32),
            Dimension::Percent(percent) => TaffyDimension::percent(percent as f32),
        }
    }
}

/// The main axis used by a flex container.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlexDirection {
    /// Lay children out horizontally.
    #[default]
    Row,
    /// Lay children out vertically.
    Column,
    /// Lay children out horizontally, from the end.
    RowReverse,
    /// Lay children out vertically, from the end.
    ColumnReverse,
}

impl From<FlexDirection> for TaffyFlexDirection {
    fn from(value: FlexDirection) -> Self {
        match value {
            FlexDirection::Row => TaffyFlexDirection::Row,
            FlexDirection::Column => TaffyFlexDirection::Column,
            FlexDirection::RowReverse => TaffyFlexDirection::RowReverse,
            FlexDirection::ColumnReverse => TaffyFlexDirection::ColumnReverse,
        }
    }
}

/// Layout properties attached to a tree node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutStyle {
    width: Dimension,
    height: Dimension,
    flex_direction: FlexDirection,
    padding: f64,
    gap: f64,
}

impl Default for LayoutStyle {
    fn default() -> Self {
        Self {
            width: Dimension::Auto,
            height: Dimension::Auto,
            flex_direction: FlexDirection::Row,
            padding: 0.0,
            gap: 0.0,
        }
    }
}

impl LayoutStyle {
    /// Create a style with automatic width/height and no padding or gap.
    pub fn new() -> Self {
        Self::default()
    }

    /// A style that fills the available space.
    pub fn fill() -> Self {
        Self::new()
            .width(Dimension::Percent(1.0))
            .height(Dimension::Percent(1.0))
    }

    /// Set the width.
    pub fn width(mut self, width: Dimension) -> Self {
        self.width = width;
        self
    }

    /// Set the height.
    pub fn height(mut self, height: Dimension) -> Self {
        self.height = height;
        self
    }

    /// Set the flex direction.
    pub fn flex_direction(mut self, flex_direction: FlexDirection) -> Self {
        self.flex_direction = flex_direction;
        self
    }

    /// Set padding on all four sides, in logical pixels.
    pub fn padding(mut self, padding: f64) -> Self {
        self.padding = padding.max(0.0);
        self
    }

    /// Set the gap between flex items, in logical pixels.
    pub fn gap(mut self, gap: f64) -> Self {
        self.gap = gap.max(0.0);
        self
    }

    pub(crate) fn to_taffy(self) -> Style {
        let padding = LengthPercentage::length(self.padding as f32);
        let gap = LengthPercentage::length(self.gap as f32);

        Style {
            size: taffy::Size {
                width: self.width.into(),
                height: self.height.into(),
            },
            flex_direction: self.flex_direction.into(),
            padding: taffy::Rect {
                left: padding,
                right: padding,
                top: padding,
                bottom: padding,
            },
            gap: taffy::Size {
                width: gap,
                height: gap,
            },
            ..Default::default()
        }
    }
}

/// Convert a logical viewport size into taffy's available space.
pub(crate) fn available_space(width: f64, height: f64) -> taffy::Size<AvailableSpace> {
    taffy::Size {
        width: AvailableSpace::Definite(width.max(0.0) as f32),
        height: AvailableSpace::Definite(height.max(0.0) as f32),
    }
}
