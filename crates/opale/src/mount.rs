//! Run-once declarative `View` protocol and facet-targeted reactive mounting.

use std::cell::RefCell;
use std::rc::Rc;

use opale_core::{DirtyFlags, NodeId, PatchQueue, UiTree, Widget};
use opale_reactive::{ReactiveRuntime, ScopeId};

/// Shared deferred patch queue populated by reactive effects and drained by the engine.
pub type SharedPatchQueue = Rc<RefCell<PatchQueue>>;

/// Context provided while mounting a [`View`] into a retained [`UiTree`].
///
/// Views run once during mounting: they allocate nodes in `tree` and register
/// fine-grained effects under `scope` that push facet-targeted patches into
/// `patches` (`PAINT` only vs `LAYOUT | PAINT` vs structural `MutateTree`).
pub struct MountCx<'a> {
    tree: &'a mut UiTree,
    scope: ScopeId,
    patches: SharedPatchQueue,
}

impl<'a> MountCx<'a> {
    /// Create a mount context targeting `tree` under `scope` and `patches`.
    pub fn new(tree: &'a mut UiTree, scope: ScopeId, patches: SharedPatchQueue) -> Self {
        Self {
            tree,
            scope,
            patches,
        }
    }

    /// The owning reactive scope for effects created during this mount.
    pub const fn scope(&self) -> ScopeId {
        self.scope
    }

    /// Clone a handle to the shared deferred [`PatchQueue`].
    pub fn patches(&self) -> SharedPatchQueue {
        Rc::clone(&self.patches)
    }

    /// Borrow the underlying retained tree.
    pub fn tree(&self) -> &UiTree {
        self.tree
    }

    /// Mutably borrow the underlying retained tree.
    pub fn tree_mut(&mut self) -> &mut UiTree {
        self.tree
    }

    /// Create a detached node inside the tree.
    pub fn create_node(&mut self, widget: impl Widget + 'static) -> NodeId {
        self.tree.create_detached(Box::new(widget))
    }

    /// Mount `view` under the current scope and return its root [`NodeId`].
    pub fn mount(&mut self, view: impl View) -> NodeId {
        view.mount(self)
    }

    /// Mount `view` under an explicit child `scope` (binding it as the active owner scope)
    /// and return its root [`NodeId`].
    pub fn mount_in_scope(&mut self, scope: ScopeId, view: impl View) -> NodeId {
        scope.run(|| {
            let mut child_cx = MountCx::new(self.tree, scope, Rc::clone(&self.patches));
            view.mount(&mut child_cx)
        })
    }

    /// Bind a reactive expression strictly to the `PAINT` facet of `node`.
    ///
    /// Changes skip layout completely and only re-record `node`'s fragment.
    pub fn bind_paint<W, V>(
        &self,
        node: NodeId,
        read: impl Fn() -> V + 'static,
        apply: impl Fn(&mut W, V) + 'static,
    ) where
        W: Widget + 'static,
        V: Clone + PartialEq + 'static,
    {
        self.bind_facet(node, DirtyFlags::PAINT, read, apply);
    }

    /// Bind a reactive expression to both `LAYOUT` and `PAINT` facets of `node`.
    pub fn bind_layout<W, V>(
        &self,
        node: NodeId,
        read: impl Fn() -> V + 'static,
        apply: impl Fn(&mut W, V) + 'static,
    ) where
        W: Widget + 'static,
        V: Clone + PartialEq + 'static,
    {
        self.bind_facet(node, DirtyFlags::LAYOUT | DirtyFlags::PAINT, read, apply);
    }

    fn bind_facet<W, V>(
        &self,
        node: NodeId,
        dirty: DirtyFlags,
        read: impl Fn() -> V + 'static,
        apply: impl Fn(&mut W, V) + 'static,
    ) where
        W: Widget + 'static,
        V: Clone + PartialEq + 'static,
    {
        let patches = Rc::clone(&self.patches);
        let apply = Rc::new(apply);
        let mut previous: Option<V> = None;

        self.scope.create_effect(move || {
            let next = read();
            // 值未变化时直接跳过补丁投递, 避免冗余重绘或重排.
            if previous.as_ref() == Some(&next) {
                return;
            }
            let apply_fn = Rc::clone(&apply);
            previous = Some(next.clone());
            patches.borrow_mut().update_widget(node, dirty, move |w| {
                if let Some(typed) = w.as_any_mut().and_then(|a| a.downcast_mut::<W>()) {
                    apply_fn(typed, next);
                }
            });
        });
    }
}

/// A declarative UI blueprint mounted once into a retained [`UiTree`].
pub trait View: 'static {
    /// Mount this view into `cx` and return its root node identifier.
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId;

    /// Erase the concrete view type into an [`AnyView`].
    fn into_any(self) -> AnyView
    where
        Self: Sized,
    {
        AnyView::new(self)
    }
}

/// A type-erased [`View`] suitable for heterogeneous collections and dynamic branches.
pub struct AnyView {
    mount_fn: Box<dyn FnOnce(&mut MountCx<'_>) -> NodeId>,
}

impl AnyView {
    /// Erase `view` into an [`AnyView`].
    pub fn new(view: impl View) -> Self {
        Self {
            mount_fn: Box::new(move |cx| view.mount(cx)),
        }
    }
}

impl View for AnyView {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        (self.mount_fn)(cx)
    }
}

/// An empty placeholder view taking zero space and painting nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmptyView;

struct EmptyWidget;
impl Widget for EmptyWidget {
    fn hit_test(&self, _bounds: opale_core::Rect, _point: opale_core::Point) -> bool {
        false
    }
}

impl View for EmptyView {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        cx.create_node(EmptyWidget)
    }
}

impl View for () {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        EmptyView.mount(cx)
    }
}

impl<V: View> View for Option<V> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        match self {
            Some(view) => view.mount(cx),
            None => EmptyView.mount(cx),
        }
    }
}

/// A sequence of child views mounted into a container (`()`, tuples up to 16, arrays, or `Vec`).
pub trait ViewSequence: 'static {
    /// Mount all children in order and return their node identifiers.
    fn mount_all(self, cx: &mut MountCx<'_>) -> Vec<NodeId>;
}

impl ViewSequence for () {
    fn mount_all(self, _cx: &mut MountCx<'_>) -> Vec<NodeId> {
        Vec::new()
    }
}

impl<V: View> ViewSequence for Vec<V> {
    fn mount_all(self, cx: &mut MountCx<'_>) -> Vec<NodeId> {
        self.into_iter().map(|v| v.mount(cx)).collect()
    }
}

impl<V: View, const N: usize> ViewSequence for [V; N] {
    fn mount_all(self, cx: &mut MountCx<'_>) -> Vec<NodeId> {
        self.into_iter().map(|v| v.mount(cx)).collect()
    }
}

macro_rules! impl_view_sequence_tuple {
    ($($name:ident),+) => {
        impl<$($name: View),+> ViewSequence for ($($name,)+) {
            #[allow(non_snake_case)]
            fn mount_all(self, cx: &mut MountCx<'_>) -> Vec<NodeId> {
                let ($($name,)+) = self;
                vec![$($name.mount(cx)),+]
            }
        }
    };
}

impl_view_sequence_tuple!(V0);
impl_view_sequence_tuple!(V0, V1);
impl_view_sequence_tuple!(V0, V1, V2);
impl_view_sequence_tuple!(V0, V1, V2, V3);
impl_view_sequence_tuple!(V0, V1, V2, V3, V4);
impl_view_sequence_tuple!(V0, V1, V2, V3, V4, V5);
impl_view_sequence_tuple!(V0, V1, V2, V3, V4, V5, V6);
impl_view_sequence_tuple!(V0, V1, V2, V3, V4, V5, V6, V7);
impl_view_sequence_tuple!(V0, V1, V2, V3, V4, V5, V6, V7, V8);
impl_view_sequence_tuple!(V0, V1, V2, V3, V4, V5, V6, V7, V8, V9);
impl_view_sequence_tuple!(V0, V1, V2, V3, V4, V5, V6, V7, V8, V9, V10);
impl_view_sequence_tuple!(V0, V1, V2, V3, V4, V5, V6, V7, V8, V9, V10, V11);
impl_view_sequence_tuple!(V0, V1, V2, V3, V4, V5, V6, V7, V8, V9, V10, V11, V12);
impl_view_sequence_tuple!(V0, V1, V2, V3, V4, V5, V6, V7, V8, V9, V10, V11, V12, V13);
impl_view_sequence_tuple!(
    V0, V1, V2, V3, V4, V5, V6, V7, V8, V9, V10, V11, V12, V13, V14
);
impl_view_sequence_tuple!(
    V0, V1, V2, V3, V4, V5, V6, V7, V8, V9, V10, V11, V12, V13, V14, V15
);

/// Root container widget holding the single mounted root view child.
struct RootHostWidget;

impl Widget for RootHostWidget {
    fn layout(
        &mut self,
        cx: &mut opale_core::LayoutCx<'_>,
        bc: opale_core::BoxConstraints,
    ) -> opale_core::Size {
        let size = bc.fill_or(opale_core::Size::ZERO);
        let child_bc = opale_core::BoxConstraints::tight(size);
        for child in cx.children() {
            cx.layout_child(child, child_bc);
            cx.place_child(child, opale_core::Point::ZERO);
        }
        size
    }

    fn hit_test(&self, _bounds: opale_core::Rect, _point: opale_core::Point) -> bool {
        false
    }
}

/// Mount a root [`View`] into a fresh [`UiTree`] inside `runtime`, draining initial patches.
///
/// `builder` and the resulting view's [`View::mount`] execute inside the runtime's
/// root scope so implicit reactive constructors (`create_signal`, `create_memo`,
/// `create_effect`) bind automatically.
pub fn mount_root_view<V: View>(
    runtime: &ReactiveRuntime,
    patches: &SharedPatchQueue,
    builder: impl FnOnce() -> V,
) -> UiTree {
    let mut tree = UiTree::new(RootHostWidget);
    let root_id = tree.root_id();
    let root_scope = runtime.root_scope();

    runtime.batch(|| {
        root_scope.run(|| {
            let view = builder();
            let mut cx = MountCx::new(&mut tree, root_scope, Rc::clone(patches));
            let child_id = view.mount(&mut cx);
            tree.set_children(root_id, vec![child_id]);
        });
    });

    drain_patches_until_quiescent(runtime, &mut tree, patches);
    tree
}

/// Apply all pending reactive patches (including nested structural mounts) until quiescent.
pub fn drain_patches_until_quiescent(
    runtime: &ReactiveRuntime,
    tree: &mut UiTree,
    patches: &SharedPatchQueue,
) -> DirtyFlags {
    let mut total = DirtyFlags::NONE;
    // 结构补丁 (Show/ForEach) 挂载新子树时可能再产生子补丁, 循环排空直到静止.
    for _ in 0..32 {
        let mut local = {
            let mut guard = patches.borrow_mut();
            if guard.is_empty() {
                break;
            }
            std::mem::take(&mut *guard)
        };
        let touched = runtime.batch(|| tree.apply_patches(&mut local));
        total |= touched;
    }
    total
}
