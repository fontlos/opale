//! Retained local-space [`SceneFragment`] paint recording and subtree caching for [`UiTree`].

use std::sync::Arc;

use kurbo::{Affine, Point, Rect, Vec2};
use opale_scene::{ClipShape, Layer, Scene, SceneFragment};

use super::{DirtyFlags, UiTree};
use crate::context::PaintCx;
use crate::{NodeId, Widget};

impl UiTree {
    /// Whether any node in this tree requires re-recording into the root [`Scene`].
    pub fn needs_paint(&self) -> bool {
        let Some(root) = self.nodes.get(self.root) else {
            return false;
        };
        root.cached_fragment.is_none()
            || root
                .dirty
                .intersects(DirtyFlags::PAINT | DirtyFlags::SUBTREE_PAINT | DirtyFlags::TRANSFORM)
    }

    /// Record the tree's drawing commands into `scene`, reusing cached [`SceneFragment`]s
    /// for subtrees without `PAINT`, `SUBTREE_PAINT`, or `TRANSFORM` dirty flags.
    pub fn paint(&mut self, scene: &mut Scene) {
        let root_fragment = self.paint_subtree_fragment(self.root, false);
        let root_origin = self
            .nodes
            .get(self.root)
            .map_or(Point::ZERO, |node| node.origin);
        if root_origin != Point::ZERO {
            scene.push_transform(Affine::translate((root_origin.x, root_origin.y)));
            scene.include_fragment(root_fragment);
            scene.pop_transform();
        } else {
            scene.include_fragment(root_fragment);
        }
    }

    fn paint_subtree_fragment(
        &mut self,
        id: NodeId,
        ancestor_disabled: bool,
    ) -> Arc<SceneFragment> {
        let (
            local_bounds,
            mut widget,
            child_count,
            clip,
            child_offset,
            visible,
            opacity,
            effective_disabled,
        ) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return Arc::new(SceneFragment::default());
            };
            // 子树绘制缓存命中: 节点与子树均未标绘制/变换脏时直接复用局部 SceneFragment.
            let needs_paint = node
                .dirty
                .intersects(DirtyFlags::PAINT | DirtyFlags::SUBTREE_PAINT | DirtyFlags::TRANSFORM);
            if !needs_paint && let Some(cached) = &node.cached_fragment {
                return Arc::clone(cached);
            }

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
            )
        };

        // 不可见或组透明度为 0 时直接跳过绘制, 仍保留已有布局占位.
        if !visible || opacity <= 0.0 {
            let empty = Arc::new(SceneFragment::default());
            if let Some(node) = self.nodes.get_mut(id) {
                node.widget = widget;
                node.cached_fragment = Some(Arc::clone(&empty));
                node.dirty
                    .remove(DirtyFlags::PAINT | DirtyFlags::SUBTREE_PAINT | DirtyFlags::TRANSFORM);
            }
            return empty;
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

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = widget;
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
            let child_origin = self.nodes.get(child).map_or(Point::ZERO, |n| n.origin);
            let effective_origin = Point::new(
                child_origin.x + child_offset.x,
                child_origin.y + child_offset.y,
            );
            let child_fragment = self.paint_subtree_fragment(child, effective_disabled);
            if effective_origin != Point::ZERO {
                local_scene
                    .push_transform(Affine::translate((effective_origin.x, effective_origin.y)));
                local_scene.include_fragment(child_fragment);
                local_scene.pop_transform();
            } else {
                local_scene.include_fragment(child_fragment);
            }
        }

        if pushed_clip {
            local_scene.pop_layer();
        }

        // 在子节点与裁切出栈之后录制前景覆盖层 (如滚动条/焦点环), 保证不被子内容遮挡.
        let mut overlay_widget = self.nodes.get_mut(id).and_then(|n| n.widget.take());
        if let Some(w) = overlay_widget.as_mut() {
            let mut cx = PaintCx::new(&mut local_scene, local_bounds, effective_disabled);
            w.paint_overlay(&mut cx);
        }
        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = overlay_widget;
        }

        if has_opacity_layer {
            local_scene.pop_layer();
        }

        let fragment = local_scene.into_fragment();
        if let Some(node) = self.nodes.get_mut(id) {
            node.cached_fragment = Some(Arc::clone(&fragment));
            node.dirty.remove(
                DirtyFlags::PAINT
                    | DirtyFlags::SUBTREE_PAINT
                    | DirtyFlags::TRANSFORM
                    | DirtyFlags::SUBTREE_TRANSFORM,
            );
        }
        fragment
    }
}
