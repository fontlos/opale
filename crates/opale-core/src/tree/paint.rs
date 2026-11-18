//! Retained local-space [`SceneFragment`] paint recording and subtree caching for [`UiTree`].

use std::sync::Arc;

use kurbo::{Affine, Point, Rect};
use opale_scene::{Scene, SceneFragment};

use super::UiTree;
use crate::{DirtyFlags, NodeId, context::PaintCx};

impl UiTree {
    /// Record the tree's drawing commands into `scene`, reusing cached [`SceneFragment`]s
    /// for subtrees without `PAINT` or `SUBTREE_PAINT` dirty flags.
    pub fn paint(&mut self, scene: &mut Scene) {
        let root_fragment = self.paint_subtree_fragment(self.root);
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

    fn paint_subtree_fragment(&mut self, id: NodeId) -> Arc<SceneFragment> {
        let (local_bounds, mut widget, children, clip) = {
            let Some(node) = self.nodes.get_mut(id) else {
                return Arc::new(SceneFragment::default());
            };
            // 子树绘制缓存命中: 节点与子树均未标绘制脏时直接复用局部 SceneFragment.
            let needs_paint = node
                .dirty
                .intersects(DirtyFlags::PAINT | DirtyFlags::SUBTREE_PAINT);
            if !needs_paint && let Some(cached) = &node.cached_fragment {
                return Arc::clone(cached);
            }

            let local_bounds = Rect::from_origin_size(Point::ZERO, node.size);
            let clip = node
                .widget
                .as_deref()
                .and_then(|w| w.clip_rect(local_bounds));
            let widget = node.widget.take();
            let children = node.children.clone();
            (local_bounds, widget, children, clip)
        };

        let mut local_scene = Scene::new();
        if let Some(w) = widget.as_mut() {
            let mut cx = PaintCx::new(&mut local_scene, local_bounds);
            w.paint(&mut cx);
        }

        if let Some(node) = self.nodes.get_mut(id) {
            node.widget = widget;
        }

        if let Some(clip_rect) = clip {
            local_scene.push_clip_rect(clip_rect);
        }

        for child in children {
            let child_origin = self.nodes.get(child).map_or(Point::ZERO, |n| n.origin);
            let child_fragment = self.paint_subtree_fragment(child);
            if child_origin != Point::ZERO {
                local_scene.push_transform(Affine::translate((child_origin.x, child_origin.y)));
                local_scene.include_fragment(child_fragment);
                local_scene.pop_transform();
            } else {
                local_scene.include_fragment(child_fragment);
            }
        }

        if clip.is_some() {
            local_scene.pop_layer();
        }

        let fragment = local_scene.into_fragment();
        if let Some(node) = self.nodes.get_mut(id) {
            node.cached_fragment = Some(Arc::clone(&fragment));
            node.dirty
                .remove(DirtyFlags::PAINT | DirtyFlags::SUBTREE_PAINT);
        }
        fragment
    }
}
