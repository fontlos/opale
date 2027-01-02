//! Internal retained [`BoxWidget`] backing declarative [`Container`](super::Container)
//! and styled layout containers.

use std::any::Any;

use opale_core::event::{EventPhase, UiEvent};
use opale_core::layout::{Alignment, BoxConstraints, EdgeInsets};
use opale_core::widget::{EventCx, LayoutCx, PaintCx, Widget};
use opale_platform::command::CursorIcon;
use opale_platform::event::PointerButton;
use opale_scene::{Brush, Point, Rect, RoundedRectRadii, Size};
use opale_theme::{ColorSpec, LinearGradient, ShadowSpec};

use super::common::{box_shadow_overflow, paint_rounded_box_radii, resolve_axis};
use crate::theme::ThemeStore;

pub(super) struct BoxVisual {
    pub(super) background: Option<ColorSpec>,
    pub(super) gradient: Option<LinearGradient>,
    pub(super) rounded: RoundedRectRadii,
    pub(super) border: Option<(f64, ColorSpec)>,
    pub(super) shadow: Option<ShadowSpec>,
}

impl Default for BoxVisual {
    fn default() -> Self {
        Self {
            background: None,
            gradient: None,
            rounded: RoundedRectRadii::from_single_radius(0.0),
            border: None,
            shadow: None,
        }
    }
}

impl BoxVisual {
    pub(super) fn uses_theme(&self) -> bool {
        self.background.is_some_and(ColorSpec::is_themed)
            || self
                .gradient
                .as_ref()
                .is_some_and(LinearGradient::is_themed)
            || self.border.is_some_and(|(_, c)| c.is_themed())
            || self.shadow.is_some_and(ShadowSpec::is_themed)
    }
}

#[derive(Default)]
pub(super) struct BoxDimensions {
    pub(super) padding: EdgeInsets,
    pub(super) width: Option<f64>,
    pub(super) height: Option<f64>,
    pub(super) min_width: Option<f64>,
    pub(super) min_height: Option<f64>,
    pub(super) max_width: Option<f64>,
    pub(super) max_height: Option<f64>,
    pub(super) alignment: Option<Alignment>,
}

// 交互回调与焦点配置单独装箱, 90% 的纯样式静态容器仅付 8 字节空指针 (None) 开销.
#[derive(Default)]
pub(super) struct BoxInteraction {
    pub(super) cursor: Option<CursorIcon>,
    pub(super) focusable: bool,
    pub(super) on_click: Option<Box<dyn FnMut()>>,
    pub(super) on_hover: Option<Box<dyn FnMut(bool)>>,
    pub(super) on_press: Option<Box<dyn FnMut(bool)>>,
    pub(super) on_focus: Option<Box<dyn FnMut(bool)>>,
}

/// Internal retained box widget backing [`Container`](super::Container) and styled layout containers.
pub(super) struct BoxWidget {
    pub(super) visual: BoxVisual,
    pub(super) dims: BoxDimensions,
    interaction: Option<Box<BoxInteraction>>,
    theme: Option<ThemeStore>,
    pressed: bool,
}

impl BoxWidget {
    pub(super) const fn new(
        visual: BoxVisual,
        dims: BoxDimensions,
        interaction: Option<Box<BoxInteraction>>,
        theme: Option<ThemeStore>,
    ) -> Self {
        Self {
            visual,
            dims,
            interaction,
            theme,
            pressed: false,
        }
    }
}

impl Widget for BoxWidget {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let d = &self.dims;
        let (min_w, max_w) = resolve_axis(
            bc.min().width,
            bc.max().width,
            d.width,
            d.min_width,
            d.max_width,
        );
        let (min_h, max_h) = resolve_axis(
            bc.min().height,
            bc.max().height,
            d.height,
            d.min_height,
            d.max_height,
        );

        let own_bc = BoxConstraints::new(Size::new(min_w, min_h), Size::new(max_w, max_h));
        let inner_bc = own_bc.deflate(d.padding);
        let child_bc = if d.alignment.is_some() {
            inner_bc.loosen()
        } else {
            inner_bc
        };

        let child_count = cx.child_count();
        let mut content = Size::ZERO;
        for idx in 0..child_count {
            if let Some(child) = cx.child_at(idx) {
                let sz = cx.layout_child(child, child_bc);
                content.width = content.width.max(sz.width);
                content.height = content.height.max(sz.height);
            }
        }

        let natural = if child_count == 0 {
            own_bc.fill_or(Size::new(
                d.width.filter(|v| v.is_finite()).unwrap_or(0.0),
                d.height.filter(|v| v.is_finite()).unwrap_or(0.0),
            ))
        } else if d.alignment.is_some() {
            own_bc.fill_or(Size::new(
                content.width + d.padding.horizontal(),
                content.height + d.padding.vertical(),
            ))
        } else {
            own_bc.constrain(Size::new(
                content.width + d.padding.horizontal(),
                content.height + d.padding.vertical(),
            ))
        };

        let inner_area = Size::new(
            (natural.width - d.padding.horizontal()).max(0.0),
            (natural.height - d.padding.vertical()).max(0.0),
        );

        for idx in 0..child_count {
            if let Some(child) = cx.child_at(idx) {
                let child_size = cx.child_size(child);
                let offset = d
                    .alignment
                    .map_or(Point::ZERO, |align| align.position(inner_area, child_size));
                cx.place_child(
                    child,
                    Point::new(d.padding.left + offset.x, d.padding.top + offset.y),
                );
            }
        }

        natural
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let bounds = cx.bounds();
        let (shadow, fill_brush, border) = if self.visual.uses_theme()
            && let Some(store) = &self.theme
        {
            store.with(|t| {
                let shadow = self.visual.shadow.and_then(|s| s.resolve(&t.shadows));
                let fill = if let Some(grad) = &self.visual.gradient {
                    Some(grad.resolve(bounds, Some(&t.colors)))
                } else {
                    self.visual
                        .background
                        .map(|c| Brush::Solid(c.resolve(&t.colors)))
                };
                let border = self.visual.border.map(|(w, c)| (w, c.resolve(&t.colors)));
                (shadow, fill, border)
            })
        } else {
            let shadow = self.visual.shadow.and_then(|s| match s {
                ShadowSpec::Fixed(bs) => Some(bs),
                ShadowSpec::Token(_) => None,
            });
            let fill = if let Some(grad) = &self.visual.gradient {
                Some(grad.resolve(bounds, None))
            } else {
                self.visual.background.and_then(|c| match c {
                    ColorSpec::Fixed(color) => Some(Brush::Solid(color)),
                    ColorSpec::Token(_) | ColorSpec::TokenAlpha(_, _) => None,
                })
            };
            let border = self.visual.border.and_then(|(w, c)| match c {
                ColorSpec::Fixed(color) => Some((w, color)),
                ColorSpec::Token(_) | ColorSpec::TokenAlpha(_, _) => None,
            });
            (shadow, fill, border)
        };

        paint_rounded_box_radii(
            cx.scene(),
            bounds,
            self.visual.rounded,
            shadow,
            fill_brush,
            border,
        );
    }

    fn visual_overflow(&self) -> EdgeInsets {
        let shadow = match self.visual.shadow {
            Some(ShadowSpec::Fixed(bs)) => Some(bs),
            Some(spec) => self
                .theme
                .as_ref()
                .and_then(|store| store.with(|t| spec.resolve(&t.shadows))),
            None => None,
        };
        shadow.map_or(EdgeInsets::ZERO, box_shadow_overflow)
    }

    fn hit_test(&self, bounds: Rect, point: Point) -> bool {
        let has_interaction = self.interaction.as_deref().is_some_and(|i| {
            i.on_click.is_some()
                || i.on_hover.is_some()
                || i.on_press.is_some()
                || i.cursor.is_some()
        });
        let interactive = has_interaction
            || self.visual.background.is_some()
            || self.visual.gradient.is_some()
            || self.visual.border.is_some();
        interactive && bounds.contains(point)
    }

    fn focusable(&self) -> bool {
        self.interaction.as_deref().is_some_and(|i| i.focusable)
    }

    fn cursor(&self) -> Option<CursorIcon> {
        self.interaction.as_deref().and_then(|i| i.cursor)
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &UiEvent) {
        if cx.phase() != EventPhase::Target {
            return;
        }
        let Some(inter) = self.interaction.as_deref_mut() else {
            return;
        };
        match event {
            UiEvent::PointerEnter { .. } => {
                if let Some(cb) = inter.on_hover.as_mut() {
                    cb(true);
                }
            }
            UiEvent::PointerLeave { .. } => {
                if let Some(cb) = inter.on_hover.as_mut() {
                    cb(false);
                }
            }
            UiEvent::PointerDown {
                pointer,
                button: PointerButton::Left,
                ..
            } => {
                if inter.on_click.is_some() || inter.on_press.is_some() {
                    self.pressed = true;
                    cx.capture_pointer(*pointer);
                    if inter.focusable {
                        cx.request_focus();
                    }
                    if let Some(cb) = inter.on_press.as_mut() {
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
                if let Some(cb) = inter.on_press.as_mut() {
                    cb(false);
                }
                if cx.bounds().contains(*position)
                    && let Some(cb) = inter.on_click.as_mut()
                {
                    cb();
                }
                cx.stop_propagation();
            }
            UiEvent::WindowFocused(false) if self.pressed => {
                // 窗口失焦时重置按下态, 防止 Alt-Tab 切换后按钮停留在按压样式.
                self.pressed = false;
                if let Some(cb) = inter.on_press.as_mut() {
                    cb(false);
                }
            }
            UiEvent::FocusIn => {
                if let Some(cb) = inter.on_focus.as_mut() {
                    cb(true);
                }
            }
            UiEvent::FocusOut => {
                if self.pressed {
                    self.pressed = false;
                    if let Some(cb) = inter.on_press.as_mut() {
                        cb(false);
                    }
                }
                if let Some(cb) = inter.on_focus.as_mut() {
                    cb(false);
                }
            }
            _ => {}
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}
