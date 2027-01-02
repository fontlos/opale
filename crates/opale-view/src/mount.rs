//! Run-once declarative `View` protocol and facet-targeted reactive mounting.

use std::cell::RefCell;
use std::rc::Rc;

use opale_core::layout::BoxConstraints;
use opale_core::tree::DirtyFlags;
use opale_core::widget::LayoutCx;
use opale_core::{NodeId, PatchQueue, UiTree, Widget};
use opale_reactive::{ReactiveRuntime, ScopeId};
use opale_scene::{Point, Rect, Size};
use opale_text::{NoopTextSystem, TextSystem};

use crate::theme::{diff_to_dirty, ensure_default_theme_on_scope, use_theme_store};

/// Shared deferred patch queue populated by reactive effects and drained by the engine.
pub type SharedPatchQueue = Rc<RefCell<PatchQueue>>;

/// Shared pluggable text shaping and font discovery runtime owned by an application driver or headless test.
pub type SharedTextSystem = Rc<RefCell<dyn TextSystem>>;

/// Wrap a concrete [`TextSystem`] implementation into a [`SharedTextSystem`] handle.
pub fn shared_text_system(system: impl TextSystem + 'static) -> SharedTextSystem {
    Rc::new(RefCell::new(system))
}

/// Context provided while mounting a [`View`] into a retained [`UiTree`].
///
/// Views run once during mounting: they allocate nodes in `tree` and register
/// fine-grained effects under `scope` that push facet-targeted patches into
/// `patches` (`PAINT` only vs `LAYOUT | PAINT` vs structural `MutateTree`).
pub struct MountCx<'a> {
    tree: &'a mut UiTree,
    scope: ScopeId,
    patches: SharedPatchQueue,
    text: SharedTextSystem,
}

impl<'a> MountCx<'a> {
    /// Create a mount context targeting `tree` under `scope`, `patches`, and `text`.
    pub fn new(
        tree: &'a mut UiTree,
        scope: ScopeId,
        patches: SharedPatchQueue,
        text: SharedTextSystem,
    ) -> Self {
        Self {
            tree,
            scope,
            patches,
            text,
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

    /// Clone a handle to the shared [`TextSystem`].
    pub fn text_system(&self) -> SharedTextSystem {
        Rc::clone(&self.text)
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
            let mut child_cx = MountCx::new(
                self.tree,
                scope,
                Rc::clone(&self.patches),
                Rc::clone(&self.text),
            );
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
        self.bind_facet(node, DirtyFlags::PAINT, None, read, apply);
    }

    pub(crate) fn bind_paint_with_initial<W, V>(
        &self,
        node: NodeId,
        initial: V,
        read: impl Fn() -> V + 'static,
        apply: impl Fn(&mut W, V) + 'static,
    ) where
        W: Widget + 'static,
        V: Clone + PartialEq + 'static,
    {
        self.bind_facet(node, DirtyFlags::PAINT, Some(initial), read, apply);
    }

    /// Bind a reactive expression to both `PAINT` and `A11Y` facets of `node` without dirtying layout.
    pub fn bind_paint_and_a11y<W, V>(
        &self,
        node: NodeId,
        read: impl Fn() -> V + 'static,
        apply: impl Fn(&mut W, V) + 'static,
    ) where
        W: Widget + 'static,
        V: Clone + PartialEq + 'static,
    {
        self.bind_facet(
            node,
            DirtyFlags::PAINT | DirtyFlags::A11Y,
            None,
            read,
            apply,
        );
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
        self.bind_facet(
            node,
            DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            None,
            read,
            apply,
        );
    }

    pub(crate) fn bind_layout_with_initial<W, V>(
        &self,
        node: NodeId,
        initial: V,
        read: impl Fn() -> V + 'static,
        apply: impl Fn(&mut W, V) + 'static,
    ) where
        W: Widget + 'static,
        V: Clone + PartialEq + 'static,
    {
        self.bind_facet(
            node,
            DirtyFlags::LAYOUT | DirtyFlags::PAINT,
            Some(initial),
            read,
            apply,
        );
    }

    fn bind_facet<W, V>(
        &self,
        node: NodeId,
        dirty: DirtyFlags,
        initial: Option<V>,
        read: impl Fn() -> V + 'static,
        apply: impl Fn(&mut W, V) + 'static,
    ) where
        W: Widget + 'static,
        V: Clone + PartialEq + 'static,
    {
        let patches = Rc::clone(&self.patches);
        let apply = Rc::new(apply);
        let mut previous: Option<V> = initial;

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
pub struct Empty;

struct EmptyWidget;
impl Widget for EmptyWidget {
    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }
}

impl View for Empty {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        cx.create_node(EmptyWidget)
    }
}

impl View for () {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        Empty.mount(cx)
    }
}

impl<V: View> View for Option<V> {
    fn mount(self, cx: &mut MountCx<'_>) -> NodeId {
        match self {
            Some(view) => view.mount(cx),
            None => Empty.mount(cx),
        }
    }
}

/// Root container widget holding the single mounted root view child.
struct RootHostWidget;

impl Widget for RootHostWidget {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, bc: BoxConstraints) -> Size {
        let size = bc.fill_or(Size::ZERO);
        let child_bc = BoxConstraints::tight(size);
        for child in cx.children() {
            cx.layout_child(child, child_bc);
            cx.place_child(child, Point::ZERO);
        }
        size
    }

    fn hit_test(&self, _bounds: Rect, _point: Point) -> bool {
        false
    }
}

/// Mount a root [`View`] into a fresh [`UiTree`] inside `runtime` using a
/// zero-dependency [`NoopTextSystem`] (no OS font scan), draining initial patches.
///
/// For apps or tests that shape or render text, prefer [`mount_root_view_with_text`].
pub fn mount_root_view<V: View>(
    runtime: &ReactiveRuntime,
    patches: &SharedPatchQueue,
    builder: impl FnOnce() -> V,
) -> UiTree {
    let text = shared_text_system(NoopTextSystem::new());
    mount_root_view_with_text(runtime, patches, &text, builder)
}

/// Mount a root [`View`] into a fresh [`UiTree`] inside `runtime` using an
/// explicit [`SharedTextSystem`], draining initial patches.
///
/// `builder` and the resulting view's [`View::mount`] execute inside the runtime's
/// root scope so implicit reactive constructors (`create_signal`, `create_memo`,
/// `create_effect`) bind automatically.
pub fn mount_root_view_with_text<V: View>(
    runtime: &ReactiveRuntime,
    patches: &SharedPatchQueue,
    text: &SharedTextSystem,
    builder: impl FnOnce() -> V,
) -> UiTree {
    let mut tree = UiTree::new(RootHostWidget);
    let root_id = tree.root_id();
    let root_scope = runtime.root_scope();

    runtime.batch(|| {
        root_scope.run(|| {
            ensure_default_theme_on_scope(root_scope);
            let root_theme = use_theme_store();
            let view = builder();
            let mut cx = MountCx::new(&mut tree, root_scope, Rc::clone(patches), Rc::clone(text));
            let child_id = view.mount(&mut cx);
            tree.set_children(root_id, vec![child_id]);

            // 每窗口仅在根作用域注册 1 个单点主题失效 Effect: 主题热切时按 ThemeDiff 一次性
            // 失效整棵树 (暗/亮仅 PAINT, 度量变更才 LAYOUT | PAINT), 控件自身零主题 Effect.
            let theme_sig = root_theme.signal();
            let mut previous = theme_sig.get_untracked();
            let patches_for_theme = Rc::clone(patches);
            root_scope.create_effect(move || {
                let next = theme_sig.get();
                let diff = previous.diff(&next);
                if diff.is_empty() {
                    return;
                }
                previous = next;
                patches_for_theme
                    .borrow_mut()
                    .invalidate_subtree(root_id, diff_to_dirty(diff));
            });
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
