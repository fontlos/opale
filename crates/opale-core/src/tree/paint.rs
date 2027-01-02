//! Retained local-space [`SceneFragment`] paint recording, pass-through fragment reuse,
//! sound viewport culling, and logical dirty-region damage computation for [`UiTree`].

use std::sync::Arc;

use kurbo::{Affine, Point, Rect, Vec2};
use opale_scene::{ClipShape, Layer, Scene, SceneFragment};

use super::{DirtyFlags, UiTree};
use crate::context::PaintCx;
use crate::layout::EdgeInsets;
use crate::{NodeId, Widget};

const MAX_DAMAGE_RECTS: usize = 8;
const DAMAGE_MERGE_GAP: f64 = 4.0;
const FULL_DAMAGE_AREA_RATIO: f64 = 0.65;

#[inline]
fn sanitize_overflow(ov: EdgeInsets) -> EdgeInsets {
    let clean = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
    EdgeInsets::ltrb(
        clean(ov.left),
        clean(ov.top),
        clean(ov.right),
        clean(ov.bottom),
    )
}

#[inline]
fn union_opt(acc: Option<Rect>, rect: Rect) -> Option<Rect> {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return acc;
    }
    Some(match acc {
        Some(prev) => prev.union(rect),
        None => rect,
    })
}

#[inline]
fn shift_rect(rect: Rect, delta: Vec2) -> Rect {
    Rect::new(
        rect.x0 + delta.x,
        rect.y0 + delta.y,
        rect.x1 + delta.x,
        rect.y1 + delta.y,
    )
}

#[inline]
fn rects_intersect(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

#[inline]
fn rects_close_or_overlap(a: Rect, b: Rect, gap: f64) -> bool {
    a.x0 <= b.x1 + gap && b.x0 <= a.x1 + gap && a.y0 <= b.y1 + gap && b.y0 <= a.y1 + gap
}

#[inline]
fn rect_contains_rect(outer: Rect, inner: Rect) -> bool {
    outer.x0 <= inner.x0 && outer.y0 <= inner.y0 && outer.x1 >= inner.x1 && outer.y1 >= inner.y1
}

#[inline]
fn clip_cull_rect(clip: &ClipShape) -> Option<Rect> {
    match clip {
        ClipShape::Rect(rect) => Some(*rect),
        ClipShape::RoundedRect(rrect) => Some(rrect.rect()),
        _ => None,
    }
}

#[inline]
fn world_visual_rect(
    visual_bounds: Option<Rect>,
    world_origin: Point,
    world_clip: Option<Rect>,
) -> Option<Rect> {
    let local = visual_bounds?;
    let world = shift_rect(local, Vec2::new(world_origin.x, world_origin.y));
    let clipped = match world_clip {
        Some(clip) => world.intersect(clip),
        None => world,
    };
    (clipped.width() > 0.0 && clipped.height() > 0.0).then_some(clipped)
}

struct DamageCollector {
    viewport: Rect,
    viewport_area: f64,
    rects: Vec<Rect>,
    full: bool,
}

impl DamageCollector {
    fn new(viewport: Rect, force_full: bool) -> Self {
        let viewport_area = (viewport.width().max(0.0)) * (viewport.height().max(0.0));
        Self {
            viewport,
            viewport_area,
            rects: Vec::new(),
            full: force_full || viewport_area <= 0.0,
        }
    }

    fn push(&mut self, rect: Rect) {
        if self.full {
            return;
        }
        if !rect.x0.is_finite()
            || !rect.y0.is_finite()
            || !rect.x1.is_finite()
            || !rect.y1.is_finite()
        {
            return;
        }
        let mut merged = rect.intersect(self.viewport);
        if merged.width() <= 0.0 || merged.height() <= 0.0 {
            return;
        }

        // 将重叠或间距不超过 DAMAGE_MERGE_GAP 的脏矩形迭代合并, 减少碎片光栅化区域.
        loop {
            let mut absorbed = false;
            let mut idx = 0;
            while idx < self.rects.len() {
                if rects_close_or_overlap(self.rects[idx], merged, DAMAGE_MERGE_GAP) {
                    merged = merged.union(self.rects.swap_remove(idx));
                    absorbed = true;
                } else {
                    idx += 1;
                }
            }
            if !absorbed {
                break;
            }
        }

        self.rects.push(merged);

        if self.rects.len() > MAX_DAMAGE_RECTS {
            self.full = true;
            self.rects.clear();
            return;
        }

        let total_area: f64 = self.rects.iter().map(|r| r.width() * r.height()).sum();
        if total_area >= self.viewport_area * FULL_DAMAGE_AREA_RATIO {
            self.full = true;
            self.rects.clear();
        }
    }

    fn push_opt(&mut self, rect: Option<Rect>) {
        if let Some(r) = rect {
            self.push(r);
        }
    }

    fn finish(self) -> Option<Vec<Rect>> {
        if self.full { None } else { Some(self.rects) }
    }
}

impl UiTree {
    /// Whether any node in this tree requires re-recording into the root [`Scene`].
    pub fn needs_paint(&self) -> bool {
        let Some(root) = self.nodes.get(self.root) else {
            return false;
        };
        !self.pending_damage.is_empty()
            || root.cached_fragment.is_none()
            || root
                .dirty
                .intersects(DirtyFlags::PAINT | DirtyFlags::SUBTREE_PAINT | DirtyFlags::TRANSFORM)
    }

    /// Record the tree's drawing commands into `scene`, reusing cached [`SceneFragment`]s
    /// for subtrees without `PAINT`, `SUBTREE_PAINT`, or `TRANSFORM` dirty flags.
    pub fn paint(&mut self, scene: &mut Scene) {
        let root_size = self
            .nodes
            .get(self.root)
            .map_or(kurbo::Size::ZERO, |node| node.size);
        let _ = self.paint_with_damage(scene, Rect::from_origin_size(Point::ZERO, root_size));
    }

    /// Record the tree's drawing commands into `scene` and return coalesced logical
    /// damage rectangles covering every visual change since the previous painted frame.
    ///
    /// Returns `None` when the entire viewport should be rendered (first paint or when
    /// damaged area exceeds the partial-damage threshold), or `Some(rects)` otherwise.
    pub fn paint_with_damage(
        &mut self,
        scene: &mut Scene,
        viewport_bounds: Rect,
    ) -> Option<Vec<Rect>> {
        self.sync_visual_bounds(self.root);
        let mut damage = DamageCollector::new(viewport_bounds, !self.has_painted_once);
        for rect in self.pending_damage.drain(..) {
            damage.push(rect);
        }

        let root_origin = self
            .nodes
            .get(self.root)
            .map_or(Point::ZERO, |node| node.origin);
        let (root_fragment, _) =
            self.paint_subtree_fragment(self.root, false, None, root_origin, None, &mut damage);
        self.has_painted_once = true;

        if root_origin != Point::ZERO {
            scene.push_transform(Affine::translate((root_origin.x, root_origin.y)));
            scene.include_fragment(root_fragment);
            scene.pop_transform();
        } else {
            scene.include_fragment(root_fragment);
        }

        damage.finish()
    }

    /// Return the cached local-space [`SceneFragment`] for `id`, if already painted.
    pub fn cached_fragment(&self, id: NodeId) -> Option<&Arc<SceneFragment>> {
        self.nodes.get(id)?.cached_fragment.as_ref()
    }

    fn sync_visual_bounds(&mut self, id: NodeId) {
        let child_count = match self.nodes.get(id) {
            Some(node) if node.visual_bounds_dirty => node.children.len(),
            _ => return,
        };
        for idx in 0..child_count {
            let Some(child) = self
                .nodes
                .get(id)
                .and_then(|n| n.children.get(idx))
                .copied()
            else {
                break;
            };
            self.sync_visual_bounds(child);
        }
        self.refresh_node_visual_bounds(id);
    }

    fn refresh_node_visual_bounds(&mut self, id: NodeId) {
        let (visible, opacity, size, overflow, clip_rect, child_offset, child_count) = {
            let Some(node) = self.nodes.get(id) else {
                return;
            };
            let visible = node.widget.as_deref().is_none_or(Widget::is_visible);
            let raw_opacity = node.widget.as_deref().map_or(1.0, Widget::opacity);
            let opacity = if raw_opacity.is_finite() {
                raw_opacity.clamp(0.0, 1.0)
            } else {
                1.0
            };
            let local_bounds = Rect::from_origin_size(Point::ZERO, node.size);
            let overflow = sanitize_overflow(
                node.widget
                    .as_deref()
                    .map_or(EdgeInsets::ZERO, Widget::visual_overflow),
            );
            let clip_rect = node
                .widget
                .as_deref()
                .and_then(|w| w.clip_shape(local_bounds))
                .and_then(|c| clip_cull_rect(&c));
            let child_offset = node
                .widget
                .as_deref()
                .map_or(Vec2::ZERO, Widget::child_offset);
            (
                visible,
                opacity,
                node.size,
                overflow,
                clip_rect,
                child_offset,
                node.children.len(),
            )
        };

        let bounds = if !visible || opacity <= 0.0 {
            None
        } else {
            let self_rect = Rect::new(
                -overflow.left,
                -overflow.top,
                size.width + overflow.right,
                size.height + overflow.bottom,
            );
            let mut acc = union_opt(None, self_rect);
            if let Some(clip) = clip_rect {
                // 存在显式矩形/圆角裁切时, 子树视觉范围不会超出裁切盒, 无需遍历子节点.
                acc = union_opt(acc, clip);
            } else {
                for idx in 0..child_count {
                    let Some(child_id) = self
                        .nodes
                        .get(id)
                        .and_then(|n| n.children.get(idx))
                        .copied()
                    else {
                        break;
                    };
                    if let Some(child) = self.nodes.get(child_id)
                        && let Some(cb) = child.visual_bounds
                    {
                        let delta = Vec2::new(
                            child.origin.x + child_offset.x,
                            child.origin.y + child_offset.y,
                        );
                        acc = union_opt(acc, shift_rect(cb, delta));
                    }
                }
            }
            acc
        };

        if let Some(node) = self.nodes.get_mut(id) {
            node.visual_bounds = bounds;
            node.visual_bounds_dirty = false;
        }
    }

    fn paint_subtree_fragment(
        &mut self,
        id: NodeId,
        ancestor_disabled: bool,
        cull_rect: Option<Rect>,
        world_origin: Point,
        world_clip: Option<Rect>,
        damage: &mut DamageCollector,
    ) -> (Arc<SceneFragment>, bool) {
        let (
            local_bounds,
            mut widget,
            child_count,
            clip,
            child_offset,
            visible,
            opacity,
            effective_disabled,
            current_world_rect,
            self_damage_needed,
        ) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return (Arc::clone(&self.empty_fragment), false);
            };
            let current_world_rect =
                world_visual_rect(node.visual_bounds, world_origin, world_clip);

            // 子树绘制缓存命中: 节点与子树均未标绘制/变换脏, 且未因视口剔除失效时直接复用局部 SceneFragment.
            let needs_paint = node
                .dirty
                .intersects(DirtyFlags::PAINT | DirtyFlags::SUBTREE_PAINT | DirtyFlags::TRANSFORM);
            let cache_valid = !needs_paint
                && (!node.cached_fragment_culled || node.cached_cull_rect == cull_rect);
            if cache_valid && let Some(cached) = &node.cached_fragment {
                // 缓存命中但父布局移动了本节点世界位置 (如 Flex 兄弟增删), 必须将新旧位置都记入脏区.
                if node.last_painted_world_rect != current_world_rect
                    || node.last_painted_world_origin != Some(world_origin)
                {
                    damage.push_opt(node.last_painted_world_rect);
                    damage.push_opt(current_world_rect);
                    node.last_painted_world_rect = current_world_rect;
                    node.last_painted_world_origin = Some(world_origin);
                }
                return (Arc::clone(cached), node.cached_fragment_culled);
            }

            let self_damage_needed = node
                .dirty
                .intersects(DirtyFlags::PAINT | DirtyFlags::TRANSFORM)
                || node.cached_fragment.is_none()
                || node.last_painted_world_origin != Some(world_origin);

            let local_bounds = Rect::from_origin_size(Point::ZERO, node.size);
            let visible = node.widget.as_deref().is_none_or(Widget::is_visible);
            let self_disabled = node.widget.as_deref().is_some_and(Widget::is_disabled);
            let effective_disabled = ancestor_disabled || self_disabled;
            let raw_opacity = node.widget.as_deref().map_or(1.0, Widget::opacity);
            let opacity = if raw_opacity.is_finite() {
                raw_opacity.clamp(0.0, 1.0)
            } else {
                1.0
            };
            let clip = node
                .widget
                .as_deref()
                .and_then(|w| w.clip_shape(local_bounds))
                .filter(|c| !matches!(c, ClipShape::None));
            let child_offset = node
                .widget
                .as_deref()
                .map_or(Vec2::ZERO, Widget::child_offset);
            let widget = node.widget.take();
            let child_count = node.children.len();
            (
                local_bounds,
                widget,
                child_count,
                clip,
                child_offset,
                visible,
                opacity,
                effective_disabled,
                current_world_rect,
                self_damage_needed,
            )
        };

        // 不可见或组透明度为 0 时直接复用共享空片段, 若此前可见则将旧区域记入脏区以清除残留.
        if !visible || opacity <= 0.0 {
            let empty = Arc::clone(&self.empty_fragment);
            if let Some(node) = self.nodes.get_mut(id) {
                damage.push_opt(node.last_painted_world_rect.take());
                node.last_painted_world_origin = Some(world_origin);
                node.widget = widget;
                node.cached_fragment = Some(Arc::clone(&empty));
                node.cached_fragment_culled = false;
                node.cached_cull_rect = None;
                node.dirty.remove(
                    DirtyFlags::PAINT
                        | DirtyFlags::SUBTREE_PAINT
                        | DirtyFlags::TRANSFORM
                        | DirtyFlags::SUBTREE_TRANSFORM,
                );
            }
            return (empty, false);
        }

        if self_damage_needed && let Some(node) = self.nodes.get(id) {
            damage.push_opt(node.last_painted_world_rect);
            damage.push_opt(current_world_rect);
        }

        let mut local_scene = Scene::new();
        let has_opacity_layer = opacity < 1.0;
        if has_opacity_layer {
            local_scene.push_layer(Layer::new().with_opacity(opacity));
        }

        if let Some(w) = widget.as_mut() {
            let mut cx = PaintCx::new(&mut local_scene, local_bounds, effective_disabled);
            w.paint(&mut cx);
        }

        let own_clip_rect = clip.as_ref().and_then(clip_cull_rect);
        let child_cull_base = match (cull_rect, own_clip_rect) {
            (Some(outer), Some(inner)) => Some(outer.intersect(inner)),
            (Some(outer), None) => Some(outer),
            (None, Some(inner)) => Some(inner),
            (None, None) => None,
        };
        let child_world_clip = match (
            world_clip,
            own_clip_rect.map(|r| shift_rect(r, Vec2::new(world_origin.x, world_origin.y))),
        ) {
            (Some(outer), Some(inner)) => Some(outer.intersect(inner)),
            (Some(outer), None) => Some(outer),
            (None, Some(inner)) => Some(inner),
            (None, None) => None,
        };

        // 单子节点无自绘/无图层/零偏移透传快路径 (Padding(0)/Align/Expanded/Disabled/Opacity(1.0)/Slot 等):
        // 直接复用子节点的 Arc<SceneFragment>, 零 Vec / Arc 堆分配.
        if !has_opacity_layer
            && clip.is_none()
            && local_scene.is_empty()
            && child_count == 1
            && let Some(child) = self.nodes.get(id).and_then(|n| n.children.first()).copied()
        {
            let (child_origin, child_visual) = self
                .nodes
                .get(child)
                .map_or((Point::ZERO, None), |n| (n.origin, n.visual_bounds));
            let effective_origin = Point::new(
                child_origin.x + child_offset.x,
                child_origin.y + child_offset.y,
            );
            if effective_origin == Point::ZERO {
                let (child_fragment, child_culled) = match child_cull_base {
                    Some(clip_r) if child_visual.is_none_or(|vb| !rects_intersect(vb, clip_r)) => {
                        if let Some(child_node) = self.nodes.get_mut(child) {
                            damage.push_opt(child_node.last_painted_world_rect.take());
                        }
                        (Arc::clone(&self.empty_fragment), true)
                    }
                    _ => self.paint_subtree_fragment(
                        child,
                        effective_disabled,
                        child_cull_base,
                        world_origin,
                        child_world_clip,
                        damage,
                    ),
                };

                if let Some(w) = widget.as_mut() {
                    let mut cx = PaintCx::new(&mut local_scene, local_bounds, effective_disabled);
                    w.paint_overlay(&mut cx);
                }

                let fragment = if local_scene.is_empty() {
                    child_fragment
                } else {
                    // 极少数无自绘/无裁切但有 paint_overlay 的透传节点, 保持子片段在前, 覆盖层在后.
                    let mut combined = Scene::new();
                    combined.include_fragment(child_fragment);
                    combined.include_fragment(local_scene.into_fragment());
                    combined.into_fragment()
                };

                if let Some(node) = self.nodes.get_mut(id) {
                    node.widget = widget;
                    node.last_painted_world_rect = current_world_rect;
                    node.last_painted_world_origin = Some(world_origin);
                    node.cached_fragment = Some(Arc::clone(&fragment));
                    node.cached_fragment_culled = child_culled;
                    node.cached_cull_rect = if child_culled { cull_rect } else { None };
                    node.dirty.remove(
                        DirtyFlags::PAINT
                            | DirtyFlags::SUBTREE_PAINT
                            | DirtyFlags::TRANSFORM
                            | DirtyFlags::SUBTREE_TRANSFORM,
                    );
                }
                return (fragment, child_culled);
            }
        }

        let pushed_clip = match clip {
            Some(ClipShape::Rect(rect)) => {
                local_scene.push_clip_rect(rect);
                true
            }
            Some(ClipShape::RoundedRect(rrect)) => {
                local_scene.push_clip_rounded_rect(rrect);
                true
            }
            Some(other) => {
                local_scene.push_layer(Layer::new().with_clip(other));
                true
            }
            None => false,
        };

        let mut any_child_culled = false;
        // 按索引访问子节点列表, 避免绘制期每脏父节点克隆 children Vec.
        for idx in 0..child_count {
            let Some(child) = self
                .nodes
                .get(id)
                .and_then(|n| n.children.get(idx))
                .copied()
            else {
                break;
            };
            let (child_origin, child_visual) = self
                .nodes
                .get(child)
                .map_or((Point::ZERO, None), |n| (n.origin, n.visual_bounds));
            let effective_origin = Point::new(
                child_origin.x + child_offset.x,
                child_origin.y + child_offset.y,
            );

            // 视口裁切剔除: 仅当存在活动裁切盒且子节点完整视觉包围盒与裁切盒不相交时跳过绘制录制.
            if let Some(clip_r) = child_cull_base {
                let visible_in_clip = child_visual.is_some_and(|vb| {
                    let shifted = shift_rect(vb, Vec2::new(effective_origin.x, effective_origin.y));
                    rects_intersect(shifted, clip_r)
                });
                if !visible_in_clip {
                    if let Some(child_node) = self.nodes.get_mut(child) {
                        damage.push_opt(child_node.last_painted_world_rect.take());
                    }
                    any_child_culled = true;
                    continue;
                }
            }

            let next_cull = child_cull_base.map(|clip_r| {
                shift_rect(clip_r, Vec2::new(-effective_origin.x, -effective_origin.y))
            });
            let child_world_origin = Point::new(
                world_origin.x + effective_origin.x,
                world_origin.y + effective_origin.y,
            );
            let (child_fragment, child_culled) = self.paint_subtree_fragment(
                child,
                effective_disabled,
                next_cull,
                child_world_origin,
                child_world_clip,
                damage,
            );
            any_child_culled |= child_culled;

            if !child_fragment.is_empty() {
                if effective_origin != Point::ZERO {
                    local_scene.push_transform(Affine::translate((
                        effective_origin.x,
                        effective_origin.y,
                    )));
                    local_scene.include_fragment(child_fragment);
                    local_scene.pop_transform();
                } else {
                    local_scene.include_fragment(child_fragment);
                }
            }
        }

        if pushed_clip {
            local_scene.pop_layer();
        }

        // 在子节点与裁切出栈之后直接复用已取出的 widget 录制前景覆盖层 (零二次 take/restore).
        if let Some(w) = widget.as_mut() {
            let mut cx = PaintCx::new(&mut local_scene, local_bounds, effective_disabled);
            w.paint_overlay(&mut cx);
        }

        if has_opacity_layer {
            local_scene.pop_layer();
        }

        // 若本节点自身就是裁切边界且未被外层裁切进一步收窄, 其片段对自身状态是完整的 (仅当自身脏或滚动时重录).
        let self_was_culled = if let Some(own_clip) = own_clip_rect {
            let externally_narrowed =
                cull_rect.is_some_and(|outer| !rect_contains_rect(outer, own_clip));
            any_child_culled && externally_narrowed
        } else {
            any_child_culled
        };

        let fragment = if local_scene.is_empty() {
            Arc::clone(&self.empty_fragment)
        } else {
            local_scene.into_fragment()
        };
        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = widget;
            node.last_painted_world_rect = current_world_rect;
            node.last_painted_world_origin = Some(world_origin);
            node.cached_fragment = Some(Arc::clone(&fragment));
            node.cached_fragment_culled = self_was_culled;
            node.cached_cull_rect = if self_was_culled { cull_rect } else { None };
            node.dirty.remove(
                DirtyFlags::PAINT
                    | DirtyFlags::SUBTREE_PAINT
                    | DirtyFlags::TRANSFORM
                    | DirtyFlags::SUBTREE_TRANSFORM,
            );
        }
        (fragment, self_was_culled)
    }
}
