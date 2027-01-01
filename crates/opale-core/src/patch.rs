//! Deferred `TreePatch` and `PatchQueue` decoupling reactive effects from `&mut UiTree`.

use crate::Widget;
use crate::a11y::Semantics;
use crate::tree::{DirtyFlags, NodeId, UiTree};

/// A type-erased mutation closure targeting a single widget instance.
pub type WidgetUpdater = Box<dyn FnOnce(&mut dyn Widget)>;

/// A type-erased structural mutation closure executed with exclusive `&mut UiTree` access.
pub type TreeMutator = Box<dyn FnOnce(&mut UiTree)>;

/// A deferred mutation applied to [`UiTree`] outside reactive effect execution.
///
/// Reactive bindings push `TreePatch` values into a [`PatchQueue`] during
/// effect flush, allowing the engine to apply every mutation in one pass with
/// exclusive `&mut UiTree` access and zero `RefCell<UiTree>` aliasing risk.
pub enum TreePatch {
    /// Mutate a widget's internal state and mark it dirty with `dirty` flags.
    UpdateWidget {
        /// Target node identifier.
        node: NodeId,
        /// Pipeline facets invalidated by this update (e.g. `PAINT` only or `LAYOUT | PAINT`).
        dirty: DirtyFlags,
        /// Closure updating the widget in place.
        apply: WidgetUpdater,
    },
    /// Replace a node's accessibility [`Semantics`] and mark `A11Y` dirty.
    SetSemantics {
        /// Target node identifier.
        node: NodeId,
        /// New semantic metadata.
        semantics: Semantics,
    },
    /// Mark `node` and all of its descendants dirty with `dirty` flags in one pass.
    ///
    /// Used by subtree-scoped state changes (such as theme switches or toggling
    /// [`Disabled`](crate::widget::Disabled)) to avoid per-widget reactive subscriptions.
    InvalidateSubtree {
        /// Subtree root node identifier.
        node: NodeId,
        /// Pipeline facets to invalidate across the entire subtree.
        dirty: DirtyFlags,
    },
    /// Execute a structural mutation directly on `&mut UiTree` (e.g. dynamic `Show`/`ForEach` mount).
    MutateTree(TreeMutator),
}

/// A FIFO queue of deferred [`TreePatch`] operations awaiting application to [`UiTree`].
#[derive(Default)]
pub struct PatchQueue {
    patches: Vec<TreePatch>,
}

impl PatchQueue {
    /// Create an empty patch queue.
    pub const fn new() -> Self {
        Self {
            patches: Vec::new(),
        }
    }

    /// Number of queued patches.
    pub fn len(&self) -> usize {
        self.patches.len()
    }

    /// Whether no patches are queued.
    pub fn is_empty(&self) -> bool {
        self.patches.is_empty()
    }

    /// Enqueue a raw [`TreePatch`].
    pub fn push(&mut self, patch: TreePatch) {
        self.patches.push(patch);
    }

    /// Enqueue a widget mutation targeting a specific pipeline facet.
    pub fn update_widget(
        &mut self,
        node: NodeId,
        dirty: DirtyFlags,
        apply: impl FnOnce(&mut dyn Widget) + 'static,
    ) {
        self.patches.push(TreePatch::UpdateWidget {
            node,
            dirty,
            apply: Box::new(apply),
        });
    }

    /// Enqueue an accessibility semantics update.
    pub fn set_semantics(&mut self, node: NodeId, semantics: Semantics) {
        self.patches
            .push(TreePatch::SetSemantics { node, semantics });
    }

    /// Enqueue a subtree-wide invalidation targeting `node` and all its descendants.
    pub fn invalidate_subtree(&mut self, node: NodeId, dirty: DirtyFlags) {
        self.patches
            .push(TreePatch::InvalidateSubtree { node, dirty });
    }

    /// Enqueue a structural tree mutation closure.
    pub fn mutate_tree(&mut self, f: impl FnOnce(&mut UiTree) + 'static) {
        self.patches.push(TreePatch::MutateTree(Box::new(f)));
    }

    /// Drain all queued patches in FIFO order.
    pub(crate) fn take_all(&mut self) -> Vec<TreePatch> {
        std::mem::take(&mut self.patches)
    }
}
