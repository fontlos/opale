//! Layer 3 open extension registry ([`ThemeExtension`] and [`ThemeExtensions`])
//! enabling higher-level component libraries to attach custom component themes
//! without modifying Opale's core [`Theme`].

use std::any::{Any, TypeId};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::theme::{Theme, ThemeDiff};

/// Trait implemented by custom component theme structs provided by higher-level
/// component libraries or application design systems.
///
/// When an extension of type `E` is not explicitly registered on a [`Theme`],
/// [`Theme::resolve_extension`] automatically derives sensible defaults via
/// [`ThemeExtension::from_theme`], ensuring dark/light hot-swapping works out of
/// the box.
pub trait ThemeExtension: Clone + PartialEq + Send + Sync + 'static {
    /// Derive default component styles from Opale's foundation [`Theme`] tokens.
    fn from_theme(theme: &Theme) -> Self;

    /// Report whether changing from `self` to `other` affects layout metrics
    /// (such as padding, sizes, or typography).
    ///
    /// Defaults to `self != other` (conservative). Override this to return
    /// `false` for color-only changes so theme switches stay `PAINT`-only.
    fn layout_affected(&self, other: &Self) -> bool {
        self != other
    }
}

#[derive(Clone)]
struct ExtensionEntry {
    value: Arc<dyn Any + Send + Sync>,
    eq_fn: fn(&dyn Any, &dyn Any) -> bool,
    layout_affected_fn: fn(&dyn Any, &dyn Any) -> bool,
}

impl ExtensionEntry {
    fn new<E: ThemeExtension>(ext: E) -> Self {
        Self {
            value: Arc::new(ext),
            eq_fn: |a, b| {
                a.downcast_ref::<E>()
                    .zip(b.downcast_ref::<E>())
                    .is_some_and(|(lhs, rhs)| lhs == rhs)
            },
            layout_affected_fn: |a, b| {
                a.downcast_ref::<E>()
                    .zip(b.downcast_ref::<E>())
                    .is_none_or(|(lhs, rhs)| lhs.layout_affected(rhs))
            },
        }
    }

    fn eq_entry(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.value, &other.value) || (self.eq_fn)(&*self.value, &*other.value)
    }

    fn layout_affected(&self, other: &Self) -> bool {
        if Arc::ptr_eq(&self.value, &other.value) {
            return false;
        }
        (self.layout_affected_fn)(&*self.value, &*other.value)
    }
}

/// Copy-on-write type-safe registry of [`ThemeExtension`] overrides stored inside [`Theme`].
#[derive(Clone, Default)]
pub struct ThemeExtensions {
    // 使用 Arc<BTreeMap> 实现 O(1) 廉价克隆与确定性遍历顺序; 空表零堆分配.
    entries: Option<Arc<BTreeMap<TypeId, ExtensionEntry>>>,
}

impl fmt::Debug for ThemeExtensions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThemeExtensions")
            .field("count", &self.len())
            .finish()
    }
}

impl PartialEq for ThemeExtensions {
    fn eq(&self, other: &Self) -> bool {
        match (&self.entries, &other.entries) {
            (None, None) => true,
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => true,
            (Some(a), Some(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b.iter())
                        .all(|((ka, va), (kb, vb))| ka == kb && va.eq_entry(vb))
            }
            (Some(a), None) | (None, Some(a)) => a.is_empty(),
        }
    }
}

impl ThemeExtensions {
    /// Create an empty extension registry without allocating.
    pub const fn new() -> Self {
        Self { entries: None }
    }

    /// Number of registered custom theme extensions.
    pub fn len(&self) -> usize {
        self.entries.as_ref().map_or(0, |m| m.len())
    }

    /// Whether no custom extensions are registered.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Insert or replace an extension override of type `E`.
    pub fn set<E: ThemeExtension>(&mut self, ext: E) {
        let map = self
            .entries
            .get_or_insert_with(|| Arc::new(BTreeMap::new()));
        Arc::make_mut(map).insert(TypeId::of::<E>(), ExtensionEntry::new(ext));
    }

    /// Remove an explicit extension override of type `E`, returning `true` if one existed.
    pub fn remove<E: ThemeExtension>(&mut self) -> bool {
        let Some(arc) = self.entries.as_mut() else {
            return false;
        };
        if !arc.contains_key(&TypeId::of::<E>()) {
            return false;
        }
        let removed = Arc::make_mut(arc).remove(&TypeId::of::<E>()).is_some();
        if arc.is_empty() {
            self.entries = None;
        }
        removed
    }

    /// Borrow a registered extension of type `E`, if explicitly present.
    pub fn get<E: ThemeExtension>(&self) -> Option<&E> {
        self.entries
            .as_ref()?
            .get(&TypeId::of::<E>())?
            .value
            .downcast_ref::<E>()
    }

    /// Classify paint and layout differences between two extension registries.
    pub fn diff(&self, other: &Self) -> ThemeDiff {
        match (&self.entries, &other.entries) {
            (None, None) => ThemeDiff::NONE,
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => ThemeDiff::NONE,
            (Some(a), None) | (None, Some(a)) => {
                if a.is_empty() {
                    ThemeDiff::NONE
                } else {
                    ThemeDiff {
                        paint: true,
                        layout: true,
                    }
                }
            }
            (Some(a), Some(b)) => {
                let mut diff = ThemeDiff::NONE;
                for (id, va) in a.iter() {
                    match b.get(id) {
                        None => {
                            return ThemeDiff {
                                paint: true,
                                layout: true,
                            };
                        }
                        Some(vb) => {
                            if !va.eq_entry(vb) {
                                diff.paint = true;
                                if va.layout_affected(vb) {
                                    diff.layout = true;
                                }
                            }
                        }
                    }
                }
                for id in b.keys() {
                    if !a.contains_key(id) {
                        return ThemeDiff {
                            paint: true,
                            layout: true,
                        };
                    }
                }
                diff
            }
        }
    }
}
