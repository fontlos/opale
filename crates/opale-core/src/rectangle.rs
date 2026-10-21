//! A filled rectangle widget.

// 命名 `Rectangle` 而不是 `Rect`, 是因为 `Rect` 已经是 kurbo 的几何类型, 也在公开 API 里.
// 圆角是可选能力; 0.8 只做纯色填充, 渐变/描边以后再加.

use kurbo::RoundedRect;

use crate::{Color, Widget, context::PaintCx};

/// A widget that fills its bounds with a solid color.
///
/// The size and position come from the node's [`LayoutStyle`](crate::LayoutStyle);
/// the widget only paints its final bounds. A positive corner radius switches
/// from a plain rectangle to a rounded path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rectangle {
    color: Color,
    corner_radius: f64,
}

impl Rectangle {
    /// Create a rectangle filled with `color` and no rounded corners.
    pub fn new(color: Color) -> Self {
        Self {
            color,
            corner_radius: 0.0,
        }
    }

    /// Set the corner radius in logical pixels.
    ///
    /// Negative values are clamped to zero. The radius is clamped again against
    /// the actual bounds during painting.
    pub fn with_corner_radius(mut self, radius: f64) -> Self {
        self.corner_radius = radius.max(0.0);
        self
    }

    /// The fill color.
    pub fn color(&self) -> Color {
        self.color
    }

    /// The corner radius in logical pixels.
    pub fn corner_radius(&self) -> f64 {
        self.corner_radius
    }
}

impl Widget for Rectangle {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clear, Dimension, LayoutStyle, PhysicalSize, Point, Rect, Size, Tree, Viewport};
    use opale_scene::{DrawOp, Scene};

    fn viewport() -> Viewport {
        Viewport::new(PhysicalSize::new(200, 100), 1.0)
    }

    #[test]
    fn paints_a_plain_rectangle() {
        let color = Color::from_rgb8(10, 20, 30);
        let mut tree = Tree::new(Rectangle::new(color));
        tree.layout(viewport());

        let mut scene = Scene::new();
        tree.paint(&mut scene);

        assert!(matches!(scene.ops(), [DrawOp::FillRect { .. }]));
    }

    #[test]
    fn paints_a_rounded_rectangle() {
        let color = Color::from_rgb8(10, 20, 30);
        let mut tree = Tree::new(Rectangle::new(color).with_corner_radius(8.0));
        tree.layout(viewport());

        let mut scene = Scene::new();
        tree.paint(&mut scene);

        assert!(matches!(scene.ops(), [DrawOp::FillRoundedRect { .. }]));
    }

    #[test]
    fn uses_the_layout_style_for_size() {
        let mut tree = Tree::new(Clear::new(Color::BLACK));
        let child = tree
            .add_child(
                tree.root_id(),
                Rectangle::new(Color::from_rgb8(1, 2, 3)),
                LayoutStyle::new()
                    .width(Dimension::length(120.0))
                    .height(Dimension::length(80.0)),
            )
            .expect("root exists");

        tree.layout(viewport());

        assert_eq!(
            tree.rect(child),
            Some(Rect::from_origin_size(Point::ZERO, Size::new(120.0, 80.0)))
        );
    }

    #[test]
    fn padded_root_insets_a_percent_child() {
        let mut tree =
            Tree::new(Clear::new(Color::BLACK)).with_root_style(LayoutStyle::fill().padding(32.0));
        let child = tree
            .add_child(
                tree.root_id(),
                Rectangle::new(Color::from_rgb8(1, 2, 3)),
                LayoutStyle::new()
                    .width(Dimension::percent(1.0))
                    .height(Dimension::percent(1.0)),
            )
            .expect("root exists");

        tree.layout(viewport());

        assert_eq!(tree.rect(child), Some(Rect::new(32.0, 32.0, 168.0, 68.0)));
    }
}
