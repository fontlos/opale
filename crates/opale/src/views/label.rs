//! Declarative [`Label`] text view and its retained `LabelWidget`.

use std::any::Any;

use opale_core::NodeId;
use opale_core::a11y::{Role, Semantics};
use opale_core::layout::BoxConstraints;
use opale_core::tree::DirtyFlags;
use opale_core::widget::{LayoutCx, PaintCx, Widget};
use opale_reactive::untracked;
use opale_scene::{Color, Point, Rect, Size};
use opale_text::{FontFamily, FontStyle, FontWeight, LineHeight, TextAlign, TextLayout, TextStyle};

use crate::mount::{MountCx, SharedTextSystem, View};
use crate::prop::{IntoProp, Prop};
use crate::theme::{use_disabled, use_foreground, use_theme};

/// Internal retained widget backing declarative [`Label`].
pub(super) struct LabelWidget {
    text_system: SharedTextSystem,
    text: String,
    style: TextStyle,
    color: Color,
    wrap: bool,
    cached_max_width: Option<f32>,
    cached_layout: Option<TextLayout>,
    #[cfg(test)]
    shape_count: usize,
}

impl LabelWidget {
    fn new(
        text_system: SharedTextSystem,
        text: String,
        style: TextStyle,
        color: Color,
        wrap: bool,
    ) -> Self {
        Self {
            text_system,
            text,
            style,
            color,
            wrap,
            cached_max_width: None,
            cached_layout: None,
            #[cfg(test)]
            shape_count: 0,
        }
    }

    fn set_text(&mut self, text: String) {
        if self.text != text {
            self.text = text;
            self.cached_layout = None;
        }
    }

    fn set_font_size(&mut self, font_size: f32) {
        let next = if font_size.is_finite() {
            font_size.max(1.0)
        } else {
            14.0
        };
        if self.style.font_size != next {
            self.style.font_size = next;
            self.cached_layout = None;
        }
    }

    fn set_color(&mut self, color: Color) {
        // 仅修改颜色不清空 cached_layout, 配合 PAINT 脏位完全跳过布局与文本塑形.
        self.color = color;
    }

    #[cfg(test)]
    pub(super) const fn shape_count(&self) -> usize {
        self.shape_count
    }
}

impl Widget for LabelWidget {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let max_width = if self.wrap && bc.max().width.is_finite() {
            Some(bc.max().width.max(0.0) as f32)
        } else {
            None
        };

        let needs_shape = self.cached_layout.is_none() || self.cached_max_width != max_width;
        if needs_shape {
            let layout = self
                .text_system
                .borrow_mut()
                .layout(&self.text, &self.style, max_width);
            self.cached_max_width = max_width;
            self.cached_layout = Some(layout);
            #[cfg(test)]
            {
                self.shape_count += 1;
            }
        }

        let Some(layout) = &self.cached_layout else {
            return bc.constrain(Size::ZERO);
        };

        // 居中或右对齐在有界 max_width 下由 parley 按 max_width 偏移字形,
        // 节点自身宽度需与该对齐宽度一致, 避免父容器再次居中导致双重偏移.
        let natural = match (self.style.align, max_width) {
            (TextAlign::Center | TextAlign::End, Some(width)) => {
                Size::new(f64::from(width), layout.height())
            }
            _ => layout.size(),
        };
        bc.constrain(natural)
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if let Some(layout) = &self.cached_layout {
            layout.paint(cx.scene(), Point::ZERO, self.color);
        }
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        // 静态文本叶节点透传命中测试, 确保 button(label("...")) 点击直接命中父按钮.
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Declarative text label view supporting reactive text, typography, wrapping, and color.
///
/// Updating text or typography invalidates `LAYOUT | PAINT` (re-shaping the text),
/// while updating `.color(...)` invalidates only `PAINT` and replays cached glyph runs
/// without re-shaping or re-laying out the tree.
pub struct Label {
    text: Prop<String>,
    font_size: Prop<f32>,
    color: Option<Prop<Color>>,
    style: TextStyle,
    wrap: bool,
}

/// Create a declarative [`Label`] displaying static or reactive text.
///
/// Unless overridden via [`.color(...)`](Label::color), text color automatically
/// follows the active [`Theme`](crate::style::Theme) and [`use_disabled`](crate::style::use_disabled).
pub fn label(text: impl IntoProp<String>) -> Label {
    let style = TextStyle::default();
    Label {
        text: text.into_prop(),
        font_size: Prop::Static(style.font_size),
        color: None,
        style,
        wrap: true,
    }
}

impl Label {
    /// Set the text foreground color (static or reactive; updates only `PAINT`).
    pub fn color(mut self, color: impl IntoProp<Color>) -> Self {
        self.color = Some(color.into_prop());
        self
    }

    /// Set the font size in logical pixels (static or reactive; updates `LAYOUT | PAINT`).
    pub fn font_size(mut self, size: impl IntoProp<f32>) -> Self {
        self.font_size = size.into_prop();
        self
    }

    /// Set the font weight (`FontWeight::NORMAL`, `FontWeight::BOLD`, etc.).
    pub const fn weight(mut self, weight: FontWeight) -> Self {
        self.style.weight = weight;
        self
    }

    /// Convenience shortcut for `FontWeight::MEDIUM`.
    pub const fn medium(self) -> Self {
        self.weight(FontWeight::MEDIUM)
    }

    /// Convenience shortcut for `FontWeight::SEMIBOLD`.
    pub const fn semibold(self) -> Self {
        self.weight(FontWeight::SEMIBOLD)
    }

    /// Convenience shortcut for `FontWeight::BOLD`.
    pub const fn bold(self) -> Self {
        self.weight(FontWeight::BOLD)
    }

    /// Set the font slant style (`Normal`, `Italic`, `Oblique`).
    pub const fn font_style(mut self, style: FontStyle) -> Self {
        self.style.style = style;
        self
    }

    /// Convenience shortcut for `FontStyle::Italic`.
    pub const fn italic(self) -> Self {
        self.font_style(FontStyle::Italic)
    }

    /// Set the primary font family.
    pub fn family(mut self, family: FontFamily) -> Self {
        self.style.family = family;
        self
    }

    /// Convenience shortcut for `FontFamily::Monospace`.
    pub fn monospace(self) -> Self {
        self.family(FontFamily::Monospace)
    }

    /// Set line height (`LineHeight::Multiple` or `LineHeight::Px`).
    pub const fn line_height(mut self, line_height: LineHeight) -> Self {
        self.style.line_height = line_height;
        self
    }

    /// Set horizontal paragraph alignment (`Start`, `Center`, `End`).
    pub const fn align(mut self, align: TextAlign) -> Self {
        self.style.align = align;
        self
    }

    /// Set extra inter-character letter spacing in logical pixels.
    pub fn letter_spacing(mut self, spacing: f32) -> Self {
        self.style = self.style.with_letter_spacing(spacing);
        self
    }

    /// Enable or disable soft line wrapping against parent `max_width` (enabled by default).
    pub const fn wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    /// Disable soft line wrapping so text lays out on a single line (unless explicit `\n` appears).
    pub const fn no_wrap(self) -> Self {
        self.wrap(false)
    }
}

impl View for Label {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        let mut style = self.style;
        let initial_text = match &self.text {
            Prop::Static(text) => text.clone(),
            Prop::Reactive(getter) => untracked(getter),
        };
        let initial_font_size = match &self.font_size {
            Prop::Static(size) => *size,
            Prop::Reactive(getter) => untracked(getter),
        };
        style = style.with_font_size(initial_font_size);

        let theme = use_theme();
        let disabled = use_disabled();
        let fg_override = use_foreground();
        let resolve_themed_color = move || {
            if disabled.is_some_and(|d| d.get()) {
                theme.with(|t| t.colors.text_disabled)
            } else if let Some(fg) = fg_override {
                fg.get()
            } else {
                theme.with(|t| t.colors.text)
            }
        };

        let initial_color = match &self.color {
            Some(Prop::Static(color)) => *color,
            Some(Prop::Reactive(getter)) => untracked(getter),
            None => untracked(resolve_themed_color),
        };

        let widget = LabelWidget::new(
            cx.text_system(),
            initial_text.clone(),
            style,
            initial_color,
            self.wrap,
        );
        let node = cx.create_node(widget);
        cx.tree_mut().set_semantics(
            node,
            Semantics::new(Role::Label).with_label(initial_text.clone()),
        );

        if let Prop::Reactive(getter) = self.text {
            let patches = cx.patches();
            let mut previous = initial_text;
            cx.scope().create_effect(move || {
                let next = getter();
                if previous == next {
                    return;
                }
                previous = next.clone();
                let semantics = Semantics::new(Role::Label).with_label(next.clone());
                let mut queue = patches.borrow_mut();
                queue.update_widget(node, DirtyFlags::LAYOUT | DirtyFlags::PAINT, move |w| {
                    if let Some(typed) =
                        w.as_any_mut().and_then(|a| a.downcast_mut::<LabelWidget>())
                    {
                        typed.set_text(next);
                    }
                });
                queue.set_semantics(node, semantics);
            });
        }

        if let Prop::Reactive(getter) = self.font_size {
            cx.bind_layout_with_initial(
                node,
                initial_font_size,
                getter,
                |w: &mut LabelWidget, size| {
                    w.set_font_size(size);
                },
            );
        }

        match self.color {
            Some(Prop::Static(_)) => {}
            Some(Prop::Reactive(getter)) => {
                cx.bind_paint_with_initial(
                    node,
                    initial_color,
                    getter,
                    |w: &mut LabelWidget, color| {
                        w.set_color(color);
                    },
                );
            }
            None => {
                // 未显式指定颜色时自动跟随 Theme / Disabled / 按钮前景色变化, 仅标 PAINT 且跳过挂载首帧冗余补丁.
                cx.bind_paint_with_initial(
                    node,
                    initial_color,
                    resolve_themed_color,
                    |w: &mut LabelWidget, color| {
                        w.set_color(color);
                    },
                );
            }
        }

        node
    }
}
