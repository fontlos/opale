//! Declarative [`Label`] text view and its retained `LabelWidget`.

use std::any::Any;

use opale_core::NodeId;
use opale_core::a11y::{Role, Semantics};
use opale_core::layout::BoxConstraints;
use opale_core::tree::DirtyFlags;
use opale_core::widget::{LayoutCx, PaintCx, Widget};
use opale_reactive::untracked;
use opale_scene::{Point, Rect, Size};
use opale_text::{FontFamily, FontStyle, FontWeight, LineHeight, TextAlign, TextLayout, TextStyle};
use opale_theme::{ColorSpec, ColorToken, ControlSize, TextRole, Theme};

use crate::mount::{MountCx, SharedTextSystem, View};
use crate::prop::{IntoColorProp, IntoProp, Prop};
use crate::theme::{
    ForegroundRole, ThemeStore, use_button_text_size, use_foreground, use_theme_store,
};

struct LabelTypographyOverrides {
    role: TextRole,
    font_size: Option<f32>,
    weight: Option<FontWeight>,
    font_style: FontStyle,
    family: Option<FontFamily>,
    line_height: Option<LineHeight>,
    align: TextAlign,
    letter_spacing: f32,
    button_size: Option<ControlSize>,
}

impl LabelTypographyOverrides {
    fn resolve(&self, theme: &Theme) -> TextStyle {
        let role_spec = theme.typography.role(self.role);
        let btn_spec = self
            .button_size
            .map(|sz| theme.components.button.size_style(sz));

        let font_size = self
            .font_size
            .or_else(|| btn_spec.map(|b| b.font_size))
            .unwrap_or(role_spec.font_size);
        let weight = self
            .weight
            .or_else(|| btn_spec.map(|b| b.font_weight))
            .unwrap_or(role_spec.weight);
        let family = self
            .family
            .clone()
            .unwrap_or_else(|| theme.typography.font_family.clone());
        let line_height = self.line_height.unwrap_or(role_spec.line_height);

        TextStyle::default()
            .with_family(family)
            .with_font_size(font_size)
            .with_weight(weight)
            .with_style(self.font_style)
            .with_line_height(line_height)
            .with_align(self.align)
            .with_letter_spacing(self.letter_spacing)
    }
}

/// Internal retained widget backing declarative [`Label`].
pub(super) struct LabelWidget {
    text_system: SharedTextSystem,
    theme: ThemeStore,
    text: String,
    typo: LabelTypographyOverrides,
    style: TextStyle,
    cached_theme_layout_version: u64,
    color: Option<ColorSpec>,
    inherited_foreground: Option<ForegroundRole>,
    wrap: bool,
    cached_max_width: Option<f32>,
    cached_layout: Option<TextLayout>,
    #[cfg(test)]
    shape_count: usize,
}

impl LabelWidget {
    fn new(
        text_system: SharedTextSystem,
        theme: ThemeStore,
        text: String,
        typo: LabelTypographyOverrides,
        color: Option<ColorSpec>,
        inherited_foreground: Option<ForegroundRole>,
        wrap: bool,
    ) -> Self {
        let style = theme.with(|t| typo.resolve(t));
        let cached_theme_layout_version = theme.layout_version();
        Self {
            text_system,
            theme,
            text,
            typo,
            style,
            cached_theme_layout_version,
            color,
            inherited_foreground,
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
        self.typo.font_size = Some(next);
        if self.style.font_size != next {
            self.style.font_size = next;
            self.cached_layout = None;
        }
    }

    fn set_color(&mut self, color: ColorSpec) {
        // 仅修改颜色不清空 cached_layout, 配合 PAINT 脏位完全跳过布局与文本塑形.
        self.color = Some(color);
    }

    fn sync_themed_typography(&mut self) {
        let version = self.theme.layout_version();
        if self.cached_theme_layout_version == version {
            return;
        }
        self.cached_theme_layout_version = version;
        let next = self.theme.with(|t| self.typo.resolve(t));
        if self.style != next {
            self.style = next;
            self.cached_layout = None;
        }
    }

    #[cfg(test)]
    pub(super) const fn shape_count(&self) -> usize {
        self.shape_count
    }
}

impl Widget for LabelWidget {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        self.sync_themed_typography();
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
            let color = match self.color {
                Some(ColorSpec::Fixed(fixed)) => fixed,
                Some(spec) => self.theme.with(|t| spec.resolve(&t.colors)),
                None => {
                    let is_disabled = cx.is_disabled();
                    self.theme.with(|t| {
                        if is_disabled {
                            t.colors.text_disabled
                        } else if let Some(fg) = self.inherited_foreground {
                            fg.resolve(t)
                        } else {
                            t.colors.text
                        }
                    })
                }
            };
            layout.paint(cx.scene(), Point::ZERO, color);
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

/// Declarative text label view supporting reactive text, semantic [`TextRole`]s,
/// typography overrides, wrapping, and zero-effect theme colors.
///
/// Updating text or typography invalidates `LAYOUT | PAINT` (re-shaping the text),
/// while updating `.color(...)` or switching dark/light themes invalidates only
/// `PAINT` and replays cached glyph runs without re-shaping.
pub struct Label {
    text: Prop<String>,
    role: TextRole,
    font_size: Option<Prop<f32>>,
    weight: Option<FontWeight>,
    font_style: FontStyle,
    family: Option<FontFamily>,
    line_height: Option<LineHeight>,
    align: TextAlign,
    letter_spacing: f32,
    color: Option<Prop<ColorSpec>>,
    wrap: bool,
}

/// Create a declarative [`Label`] displaying static or reactive text.
///
/// Unless explicitly overridden, font metrics follow the active [`Theme`] (and any
/// enclosing [`Button`](super::Button)'s [`ControlSize`]), while color automatically
/// follows `disabled` state, enclosing button foreground, and `theme.colors.text`
/// with zero per-label reactive theme effects.
pub fn label(text: impl IntoProp<String>) -> Label {
    Label {
        text: text.into_prop(),
        role: TextRole::Body,
        font_size: None,
        weight: None,
        font_style: FontStyle::Normal,
        family: None,
        line_height: None,
        align: TextAlign::Start,
        letter_spacing: 0.0,
        color: None,
        wrap: true,
    }
}

impl Label {
    /// Select a semantic [`TextRole`] resolved from `theme.typography`.
    pub const fn role(mut self, role: TextRole) -> Self {
        self.role = role;
        self
    }

    /// Convenience shortcut for [`TextRole::Caption`].
    pub const fn caption(self) -> Self {
        self.role(TextRole::Caption)
    }

    /// Convenience shortcut for [`TextRole::Body`].
    pub const fn body(self) -> Self {
        self.role(TextRole::Body)
    }

    /// Convenience shortcut for [`TextRole::BodyStrong`].
    pub const fn body_strong(self) -> Self {
        self.role(TextRole::BodyStrong)
    }

    /// Convenience shortcut for [`TextRole::Subtitle`].
    pub const fn subtitle(self) -> Self {
        self.role(TextRole::Subtitle)
    }

    /// Convenience shortcut for [`TextRole::Heading`].
    pub const fn heading(self) -> Self {
        self.role(TextRole::Heading)
    }

    /// Style this label with the muted secondary text token ([`ColorToken::TextMuted`]).
    pub fn muted(self) -> Self {
        self.color(ColorToken::TextMuted)
    }

    /// Set the text foreground color (`Color`, [`ColorToken`], [`ColorSpec`], or reactive; updates only `PAINT`).
    pub fn color(mut self, color: impl IntoColorProp) -> Self {
        self.color = Some(color.into_color_prop());
        self
    }

    /// Set the font size in logical pixels (static or reactive; updates `LAYOUT | PAINT`).
    pub fn font_size(mut self, size: impl IntoProp<f32>) -> Self {
        self.font_size = Some(size.into_prop());
        self
    }

    /// Set the font weight (`FontWeight::NORMAL`, `FontWeight::BOLD`, etc.).
    pub const fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = Some(weight);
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
        self.font_style = style;
        self
    }

    /// Convenience shortcut for `FontStyle::Italic`.
    pub const fn italic(self) -> Self {
        self.font_style(FontStyle::Italic)
    }

    /// Set the primary font family.
    pub fn family(mut self, family: FontFamily) -> Self {
        self.family = Some(family);
        self
    }

    /// Convenience shortcut for `FontFamily::Monospace`.
    pub fn monospace(self) -> Self {
        self.family(FontFamily::Monospace)
    }

    /// Set line height (`LineHeight::Multiple` or `LineHeight::Px`).
    pub const fn line_height(mut self, line_height: LineHeight) -> Self {
        self.line_height = Some(line_height);
        self
    }

    /// Set horizontal paragraph alignment (`Start`, `Center`, `End`).
    pub const fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Set extra inter-character letter spacing in logical pixels.
    pub fn letter_spacing(mut self, spacing: f32) -> Self {
        self.letter_spacing = if spacing.is_finite() { spacing } else { 0.0 };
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
        let initial_text = match &self.text {
            Prop::Static(text) => text.clone(),
            Prop::Reactive(getter) => untracked(getter),
        };
        let initial_font_size = match &self.font_size {
            Some(Prop::Static(size)) => Some(*size),
            Some(Prop::Reactive(getter)) => Some(untracked(getter)),
            None => None,
        };
        let initial_color = match &self.color {
            Some(Prop::Static(spec)) => Some(*spec),
            Some(Prop::Reactive(getter)) => Some(untracked(getter)),
            None => None,
        };

        let theme = use_theme_store();
        let inherited_foreground = use_foreground();
        let button_size = if self.role == TextRole::Body {
            use_button_text_size()
        } else {
            None
        };

        let typo = LabelTypographyOverrides {
            role: self.role,
            font_size: initial_font_size,
            weight: self.weight,
            font_style: self.font_style,
            family: self.family,
            line_height: self.line_height,
            align: self.align,
            letter_spacing: self.letter_spacing,
            button_size,
        };

        let widget = LabelWidget::new(
            cx.text_system(),
            theme,
            initial_text.clone(),
            typo,
            initial_color,
            inherited_foreground,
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

        if let Some(Prop::Reactive(getter)) = self.font_size
            && let Some(initial) = initial_font_size
        {
            cx.bind_layout_with_initial(node, initial, getter, |w: &mut LabelWidget, size| {
                w.set_font_size(size);
            });
        }

        if let Some(Prop::Reactive(getter)) = self.color
            && let Some(initial) = initial_color
        {
            cx.bind_paint_with_initial(node, initial, getter, |w: &mut LabelWidget, color| {
                w.set_color(color);
            });
        }

        node
    }
}
