//! Display list replay from `opale-scene` onto `vello_cpu::RenderContext`.

use std::collections::HashMap;
use std::sync::Arc;

use opale_scene::resource::{FontId, ImageId};
use opale_scene::{
    Affine, BlendMode, BoxShadow, Brush, ClipShape, Color, DrawOp, Fill, ImageQuality, Rect,
    RoundedRect, RoundedRectRadii, Scene, SceneFragment, Stroke,
};
use vello_cpu::kurbo::Shape;
use vello_cpu::peniko::FontData as VelloFontData;
use vello_cpu::{Glyph, Image, ImageSource, Pixmap, RenderContext, Resources};

// 限制 SceneFragment 嵌套深度, 防止异常递归场景触发栈溢出.
const MAX_FRAGMENT_DEPTH: usize = 64;
const PATH_TOLERANCE: f64 = 0.1;

#[allow(clippy::too_many_arguments)]
pub(crate) fn replay_scene(
    context: &mut RenderContext,
    resources: &mut Resources,
    images: &HashMap<ImageId, Arc<Pixmap>>,
    fonts: &HashMap<FontId, VelloFontData>,
    scene: &Scene,
    scale_factor: f64,
    damage_bounds: Option<Rect>,
    layer_stack: &mut Vec<bool>,
) {
    let safe_scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let scale = Affine::scale(safe_scale);
    layer_stack.clear();
    replay_fragment(
        context,
        resources,
        images,
        fonts,
        scene.as_fragment(),
        scale,
        damage_bounds,
        0,
        layer_stack,
    );
}

#[inline]
fn transformed_aabb(transform: Affine, rect: Rect) -> Rect {
    let p0 = transform * opale_scene::Point::new(rect.x0, rect.y0);
    let p1 = transform * opale_scene::Point::new(rect.x1, rect.y0);
    let p2 = transform * opale_scene::Point::new(rect.x1, rect.y1);
    let p3 = transform * opale_scene::Point::new(rect.x0, rect.y1);
    let min_x = p0.x.min(p1.x).min(p2.x).min(p3.x);
    let min_y = p0.y.min(p1.y).min(p2.y).min(p3.y);
    let max_x = p0.x.max(p1.x).max(p2.x).max(p3.x);
    let max_y = p0.y.max(p1.y).max(p2.y).max(p3.y);
    Rect::new(min_x, min_y, max_x, max_y)
}

#[inline]
fn intersects_damage(damage_bounds: Option<Rect>, transform: Affine, rect: Rect) -> bool {
    let Some(bounds) = damage_bounds else {
        return true;
    };
    let aabb = transformed_aabb(transform, rect);
    // 预留 1px 抗锯齿边界, 避免边缘像素被误剔除.
    aabb.x0 <= bounds.x1 + 1.0
        && bounds.x0 <= aabb.x1 + 1.0
        && aabb.y0 <= bounds.y1 + 1.0
        && bounds.y0 <= aabb.y1 + 1.0
}

#[allow(clippy::too_many_arguments)]
fn replay_fragment(
    context: &mut RenderContext,
    resources: &mut Resources,
    images: &HashMap<ImageId, Arc<Pixmap>>,
    fonts: &HashMap<FontId, VelloFontData>,
    source: &SceneFragment,
    outer_transform: Affine,
    damage_bounds: Option<Rect>,
    depth: usize,
    layer_stack: &mut Vec<bool>,
) {
    if depth > MAX_FRAGMENT_DEPTH {
        return;
    }

    // 记录进入当前片段时的图层栈基准深度, 复用共享栈且确保子片段无法越界弹出父图层.
    let base_len = layer_stack.len();

    for op in source.ops() {
        match op {
            DrawOp::FillRect {
                rect,
                brush,
                transform,
            } => {
                let xf = outer_transform * *transform;
                if !intersects_damage(damage_bounds, xf, *rect) {
                    continue;
                }
                set_brush(context, brush);
                context.set_fill_rule(Fill::NonZero);
                context.set_transform(xf);
                context.fill_rect(rect);
            }
            DrawOp::FillRoundedRect {
                rrect,
                brush,
                transform,
            } => {
                let xf = outer_transform * *transform;
                if !intersects_damage(damage_bounds, xf, rrect.rect()) {
                    continue;
                }
                set_brush(context, brush);
                context.set_fill_rule(Fill::NonZero);
                context.set_transform(xf);
                context.fill_path(&rrect.to_path(PATH_TOLERANCE));
            }
            DrawOp::StrokeRoundedRect {
                rrect,
                stroke_width,
                brush,
                transform,
            } => {
                if *stroke_width > 0.0 {
                    let xf = outer_transform * *transform;
                    let half = *stroke_width * 0.5;
                    if !intersects_damage(damage_bounds, xf, rrect.rect().inflate(half, half)) {
                        continue;
                    }
                    set_brush(context, brush);
                    context.set_stroke(Stroke::new(*stroke_width));
                    context.set_transform(xf);
                    context.stroke_path(&rrect.to_path(PATH_TOLERANCE));
                }
            }
            DrawOp::BoxShadow {
                rrect,
                shadow,
                transform,
            } => {
                render_box_shadow(context, *rrect, *shadow, outer_transform * *transform);
            }
            DrawOp::FillPath {
                path,
                fill_rule,
                brush,
                transform,
            } => {
                if let Some(bez_path) = source.path(*path) {
                    set_brush(context, brush);
                    context.set_fill_rule(*fill_rule);
                    context.set_transform(outer_transform * *transform);
                    context.fill_path(bez_path);
                }
            }
            DrawOp::StrokePath {
                path,
                stroke,
                brush,
                transform,
            } => {
                if let Some(bez_path) = source.path(*path) {
                    set_brush(context, brush);
                    context.set_stroke(stroke.clone());
                    context.set_transform(outer_transform * *transform);
                    context.stroke_path(bez_path);
                }
            }
            DrawOp::DrawImage {
                image,
                rect,
                opacity,
                quality,
                transform,
            } => {
                let xf = outer_transform * *transform;
                if !intersects_damage(damage_bounds, xf, *rect) {
                    continue;
                }
                if let Some(pixmap) = images.get(image) {
                    render_image(context, pixmap, *rect, *opacity, *quality, xf);
                }
            }
            DrawOp::DrawGlyphRun {
                font,
                font_size,
                glyphs,
                normalized_coords,
                glyph_transform,
                hint,
                brush,
                transform,
            } => {
                if *font_size > 0.0
                    && let Some(font_data) = fonts.get(font)
                    && let Some(glyph_slice) = source.glyphs(glyphs.clone())
                    && !glyph_slice.is_empty()
                {
                    let coords = source
                        .normalized_coords(normalized_coords.clone())
                        .unwrap_or(&[]);
                    set_brush(context, brush);
                    context.set_transform(outer_transform * *transform);

                    let mut run = context
                        .glyph_run(resources, font_data)
                        .font_size(*font_size)
                        .hint(*hint)
                        .normalized_coords(coords);
                    if let Some(glyph_tx) = glyph_transform {
                        run = run.glyph_transform(*glyph_tx);
                    }
                    // 单个坏字形或异常字体表不应阻断整帧重放, 安全忽略返回错误.
                    let _ = run.fill_glyphs(glyph_slice.iter().map(|g| Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    }));
                }
            }
            DrawOp::PushLayer { layer, transform } => {
                let clip_path = match layer.clip {
                    ClipShape::None => None,
                    ClipShape::Rect(rect) => Some(rect.to_path(PATH_TOLERANCE)),
                    ClipShape::RoundedRect(rrect) => Some(rrect.to_path(PATH_TOLERANCE)),
                    ClipShape::Path(id) => source.path(id).cloned(),
                    _ => None,
                };
                let blend = (layer.blend_mode != BlendMode::default()).then_some(layer.blend_mode);
                let safe_opacity = if layer.opacity.is_finite() {
                    layer.opacity.clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let opacity = (safe_opacity < 1.0).then_some(safe_opacity);

                if clip_path.is_some() || blend.is_some() || opacity.is_some() {
                    context.set_transform(outer_transform * *transform);
                    context.push_layer(clip_path.as_ref(), blend, opacity, None, None);
                    layer_stack.push(true);
                } else {
                    layer_stack.push(false);
                }
            }
            DrawOp::PopLayer => {
                if layer_stack.len() > base_len && layer_stack.pop() == Some(true) {
                    context.pop_layer();
                }
            }
            DrawOp::IncludeFragment {
                fragment,
                transform,
            } => {
                replay_fragment(
                    context,
                    resources,
                    images,
                    fonts,
                    fragment.as_ref(),
                    outer_transform * *transform,
                    damage_bounds,
                    depth + 1,
                    layer_stack,
                );
            }
            _ => {}
        }
    }

    // 兜底关闭当前片段内未配对的图层, 避免影响后续帧或父片段.
    while layer_stack.len() > base_len {
        if layer_stack.pop() == Some(true) {
            context.pop_layer();
        }
    }
}

fn set_brush(context: &mut RenderContext, brush: &Brush) {
    context.set_paint_transform(Affine::IDENTITY);
    match brush {
        Brush::Solid(color) => context.set_paint(*color),
        Brush::Gradient(gradient) => context.set_paint(gradient.clone()),
        _ => context.set_paint(Color::TRANSPARENT),
    }
}

fn render_image(
    context: &mut RenderContext,
    pixmap: &Arc<Pixmap>,
    rect: Rect,
    opacity: f32,
    quality: ImageQuality,
    transform: Affine,
) {
    let pw = f64::from(pixmap.width());
    let ph = f64::from(pixmap.height());
    if pw <= 0.0 || ph <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 || opacity <= 0.0 {
        return;
    }

    // 将源图像坐标 [0..pw, 0..ph] 映射到目标逻辑矩形 rect.
    let paint_transform = Affine::translate((rect.x0, rect.y0))
        * Affine::scale_non_uniform(rect.width() / pw, rect.height() / ph);

    let image = Image {
        image: ImageSource::Pixmap(Arc::clone(pixmap)),
        sampler: vello_cpu::peniko::ImageSampler {
            x_extend: vello_cpu::peniko::Extend::Pad,
            y_extend: vello_cpu::peniko::Extend::Pad,
            quality,
            alpha: opacity,
        },
    };

    context.set_transform(transform);
    context.set_paint(image);
    context.set_paint_transform(paint_transform);
    context.set_fill_rule(Fill::NonZero);
    context.fill_rect(&rect);
    context.set_paint_transform(Affine::IDENTITY);
}

fn render_box_shadow(
    context: &mut RenderContext,
    rrect: RoundedRect,
    shadow: BoxShadow,
    transform: Affine,
) {
    context.set_paint_transform(Affine::IDENTITY);
    context.set_transform(transform);

    if shadow.inset {
        render_inset_shadow(context, rrect, shadow);
        return;
    }

    let base = rrect.rect();
    let spread = shadow.spread_radius;
    let expanded = Rect::new(
        base.x0 - spread + shadow.offset.x,
        base.y0 - spread + shadow.offset.y,
        base.x1 + spread + shadow.offset.x,
        base.y1 + spread + shadow.offset.y,
    );
    if expanded.width() <= 0.0 || expanded.height() <= 0.0 {
        return;
    }

    let radii = rrect.radii();
    let avg_radius = ((radii.top_left + radii.top_right + radii.bottom_right + radii.bottom_left)
        * 0.25
        + spread)
        .max(0.0);

    if shadow.blur_radius > 0.0 {
        // vello_cpu 提供解析高斯模糊圆角矩形, 适合桌面外阴影的高效光栅化.
        let std_dev = (shadow.blur_radius * 0.5) as f32;
        context.set_paint(shadow.color);
        context.fill_blurred_rounded_rect(&expanded, avg_radius as f32, std_dev);
    } else {
        let shadow_rrect = RoundedRect::from_rect(
            expanded,
            RoundedRectRadii::new(
                (radii.top_left + spread).max(0.0),
                (radii.top_right + spread).max(0.0),
                (radii.bottom_right + spread).max(0.0),
                (radii.bottom_left + spread).max(0.0),
            ),
        );
        context.set_paint(shadow.color);
        context.set_fill_rule(Fill::NonZero);
        context.fill_path(&shadow_rrect.to_path(PATH_TOLERANCE));
    }
}

fn render_inset_shadow(context: &mut RenderContext, rrect: RoundedRect, shadow: BoxShadow) {
    let clip_path = rrect.to_path(PATH_TOLERANCE);
    let spread = shadow.spread_radius;
    let base = rrect.rect();
    let inner = Rect::new(
        base.x0 + spread + shadow.offset.x,
        base.y0 + spread + shadow.offset.y,
        base.x1 - spread + shadow.offset.x,
        base.y1 - spread + shadow.offset.y,
    );
    let radii = rrect.radii();
    let avg_radius = ((radii.top_left + radii.top_right + radii.bottom_right + radii.bottom_left)
        * 0.25
        - spread)
        .max(0.0);

    context.set_paint(shadow.color);
    if shadow.blur_radius > 0.0 && inner.width() > 0.0 && inner.height() > 0.0 {
        // vello_cpu 0.5 提供 fill_blurred_rounded_rect_in 直接在 clip_path 内绘制反转模糊阴影, 无需额外裁切层.
        let std_dev = (shadow.blur_radius * 0.5) as f32;
        context.set_fill_rule(Fill::NonZero);
        context.fill_blurred_rounded_rect_in(&clip_path, &inner, avg_radius as f32, std_dev, true);
        return;
    }

    // 非模糊或内框退化分支通过裁切层限制在 rrect 内部绘制.
    context.push_layer(Some(&clip_path), None, None, None, None);
    if inner.width() <= 0.0 || inner.height() <= 0.0 {
        context.set_fill_rule(Fill::NonZero);
        context.fill_rect(&base);
    } else {
        let outer = base.inflate(
            shadow.offset.x.abs() + spread.abs() + 8.0,
            shadow.offset.y.abs() + spread.abs() + 8.0,
        );
        let inner_rrect = RoundedRect::from_rect(
            inner,
            RoundedRectRadii::new(
                (radii.top_left - spread).max(0.0),
                (radii.top_right - spread).max(0.0),
                (radii.bottom_right - spread).max(0.0),
                (radii.bottom_left - spread).max(0.0),
            ),
        );
        let mut ring = outer.to_path(PATH_TOLERANCE);
        ring.extend(inner_rrect.to_path(PATH_TOLERANCE));
        context.set_fill_rule(Fill::EvenOdd);
        context.fill_path(&ring);
    }
    context.pop_layer();
}
