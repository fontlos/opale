//! Declarative [`Container`] box view and its retained `ContainerWidget`.

use std::any::Any;

use opale_core::{
    Alignment, BoxConstraints, CursorIcon, EdgeInsets, EventCx, EventPhase, LayoutCx, NodeId,
    PaintCx, Point, PointerButton, Rect, Size, UiEvent, Widget,
};
use opale_scene::{BoxShadow, Color, RoundedRect};

use super::box_style::{BoxStyle, impl_box_style_methods};
use crate::mount::{AnyView, MountCx, View};

/// Internal retained widget backing declarative [`Container`] and styled layout containers.
pub(super) struct ContainerWidget {
    pub(super) background: Option<Color>,
    pub(super) rounded: f64,
    pub(super) border: Option<(f64, Color)>,
    pub(super) shadow: Option<BoxShadow>,
    pub(super) padding: EdgeInsets,
    pub(super) width: Option<f64>,
    pub(super) height: Option<f64>,
    pub(super) alignment: Option<Alignment>,
    pub(super) cursor: Option<CursorIcon>,
    pub(super) focusable: bool,
    pub(super) on_click: Option<Box<dyn FnMut()>>,
    pub(super) on_hover: Option<Box<dyn FnMut(bool)>>,
    pub(super) on_press: Option<Box<dyn FnMut(bool)>>,
    pub(super) pressed: bool,
}

impl Widget for ContainerWidget {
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

        let own_bc = BoxConstraints::new(Size::new(min_w, min_h), Size::new(max_w, max_h));
        let inner_bc = own_bc.deflate(self.padding);
        let child_bc = if self.alignment.is_some() {
            inner_bc.loosen()
        } else {
            inner_bc
        };

        let children = cx.children();
        let mut content = Size::ZERO;
        for &child in &children {
            let sz = cx.layout_child(child, child_bc);
            content.width = content.width.max(sz.width);
            content.height = content.height.max(sz.height);
        }

        let natural = if children.is_empty() {
            own_bc.fill_or(Size::new(
                self.width.unwrap_or(0.0),
                self.height.unwrap_or(0.0),
            ))
        } else if self.alignment.is_some() {
            own_bc.fill_or(Size::new(
                content.width + self.padding.horizontal(),
                content.height + self.padding.vertical(),
            ))
        } else {
            own_bc.constrain(Size::new(
                content.width + self.padding.horizontal(),
                content.height + self.padding.vertical(),
            ))
        };

        let inner_area = Size::new(
            (natural.width - self.padding.horizontal()).max(0.0),
            (natural.height - self.padding.vertical()).max(0.0),
        );

        for child in children {
            let child_size = cx.child_size(child);
            let offset = self
                .alignment
                .map_or(Point::ZERO, |align| align.position(inner_area, child_size));
            cx.place_child(
                child,
                Point::new(self.padding.left + offset.x, self.padding.top + offset.y),
            );
        }

        natural
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let bounds = cx.bounds();
        let rrect = RoundedRect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y1, self.rounded);

        if let Some(shadow) = self.shadow {
            cx.scene().box_shadow(rrect, shadow);
        }

        if let Some(bg) = self.background {
            if self.rounded > 0.0 {
                cx.scene().fill_rounded_rect(rrect, bg);
            } else {
                cx.scene().fill_rect(bounds, bg);
            }
        }

        if let Some((width, color)) = self.border
            && width > 0.0
        {
            // 描边向内缩半个线宽, 避免裁切边缘发虚.
            let half = width * 0.5;
            let inset = Rect::new(
                bounds.x0 + half,
                bounds.y0 + half,
                (bounds.x1 - half).max(bounds.x0 + half),
                (bounds.y1 - half).max(bounds.y0 + half),
            );
            let stroke_rrect = RoundedRect::from_rect(inset, (self.rounded - half).max(0.0));
            cx.scene().stroke_rounded_rect(stroke_rrect, width, color);
        }
    }

    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        let interactive = self.on_click.is_some()
            || self.on_hover.is_some()
            || self.on_press.is_some()
            || self.cursor.is_some()
            || self.background.is_some()
            || self.border.is_some();
        interactive && bounds.contains(point)
    }

    fn focusable(&self) -> bool {
        self.focusable
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
        if cx.phase() != EventPhase::Target {
            return;
        }
        match event {
            UiEvent::PointerEnter { .. } => {
                if let Some(cursor) = self.cursor {
                    cx.set_cursor(cursor);
                }
                if let Some(cb) = self.on_hover.as_mut() {
                    cb(true);
                }
            }
            UiEvent::PointerLeave { .. } => {
                if self.cursor.is_some() {
                    cx.set_cursor(CursorIcon::Default);
                }
                if let Some(cb) = self.on_hover.as_mut() {
                    cb(false);
                }
            }
            UiEvent::PointerDown {
                pointer,
                button: PointerButton::Left,
                ..
            } => {
                if self.on_click.is_some() || self.on_press.is_some() {
                    self.pressed = true;
                    cx.capture_pointer(*pointer);
                    if self.focusable {
                        cx.request_focus();
                    }
                    if let Some(cb) = self.on_press.as_mut() {
                        cb(true);
                    }
                    cx.stop_propagation();
                }
            }
            UiEvent::PointerUp {
                button: PointerButton::Left,
                position,
                ..
            } if self.pressed => {
                self.pressed = false;
                if let Some(cb) = self.on_press.as_mut() {
                    cb(false);
                }
                if cx.bounds().contains(*position)
                    && let Some(cb) = self.on_click.as_mut()
                {
                    cb();
                }
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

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

    impl_box_style_methods!();
}

impl View for Container {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let child_id = self.child.map(|child| child.mount(cx));
        self.style.mount_with_child(cx, child_id)
    }
}
