//! Unified static-or-reactive property conversion (`Prop<T>` and `IntoProp<T>`).

use opale_core::layout::EdgeInsets;
use opale_reactive::{Memo, ReadSignal, Signal};
use opale_scene::{BoxShadow, Color};

use crate::theme::Theme;

/// A property value that is either fixed at mount time or driven by a reactive getter.
///
/// Static values avoid allocating a reactive effect entirely, while reactive
/// values (`Signal`, `Memo`, or closures) bind to the owning node's facet.
pub enum Prop<T> {
    /// A static value evaluated once during view construction.
    Static(T),
    /// A reactive getter re-evaluated whenever tracked dependencies change.
    Reactive(Box<dyn Fn() -> T>),
}

/// Converts static values, [`Signal<T>`], [`ReadSignal<T>`], [`Memo<T>`], or reactive closures into [`Prop<T>`].
pub trait IntoProp<T> {
    /// Convert `self` into a [`Prop<T>`].
    fn into_prop(self) -> Prop<T>;
}

impl<T> IntoProp<T> for Prop<T> {
    fn into_prop(self) -> Prop<T> {
        self
    }
}

impl<T: Clone + 'static> IntoProp<T> for Signal<T> {
    fn into_prop(self) -> Prop<T> {
        Prop::Reactive(Box::new(move || self.get()))
    }
}

impl<T: Clone + 'static> IntoProp<T> for ReadSignal<T> {
    fn into_prop(self) -> Prop<T> {
        Prop::Reactive(Box::new(move || self.get()))
    }
}

impl<T: Clone + 'static> IntoProp<T> for Memo<T> {
    fn into_prop(self) -> Prop<T> {
        Prop::Reactive(Box::new(move || self.get()))
    }
}

impl<F, T> IntoProp<T> for F
where
    F: Fn() -> T + 'static,
{
    fn into_prop(self) -> Prop<T> {
        Prop::Reactive(Box::new(self))
    }
}

macro_rules! impl_static_prop {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl IntoProp<$ty> for $ty {
                fn into_prop(self) -> Prop<$ty> {
                    Prop::Static(self)
                }
            }
        )+
    };
}

impl_static_prop!(Color, BoxShadow, f64, f32, bool, EdgeInsets, String, Theme);

impl IntoProp<String> for &'static str {
    fn into_prop(self) -> Prop<String> {
        Prop::Static(self.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use opale_reactive::ReactiveRuntime;

    use super::*;

    #[test]
    fn static_signal_memo_and_closure_convert_into_prop() {
        assert!(matches!(Color::WHITE.into_prop(), Prop::Static(_)));
        assert!(matches!(42.0_f64.into_prop(), Prop::Static(v) if v == 42.0));
        assert!(matches!("hello".into_prop(), Prop::Static(s) if s == "hello"));

        let rt = ReactiveRuntime::new();
        rt.enter(|| {
            let sig = rt.root_scope().create_signal(10.0_f64);
            let doubled = rt.root_scope().create_memo(move || sig.get() * 2.0);
            let ro_sig = sig.read_only();
            let ro_memo = doubled.read_only();

            match sig.into_prop() {
                Prop::Reactive(getter) => assert_eq!(getter(), 10.0),
                Prop::Static(_) => panic!("Signal should convert into Prop::Reactive"),
            }
            match ro_sig.into_prop() {
                Prop::Reactive(getter) => assert_eq!(getter(), 10.0),
                Prop::Static(_) => panic!("ReadSignal should convert into Prop::Reactive"),
            }
            match doubled.into_prop() {
                Prop::Reactive(getter) => assert_eq!(getter(), 20.0),
                Prop::Static(_) => panic!("Memo should convert into Prop::Reactive"),
            }
            match ro_memo.into_prop() {
                Prop::Reactive(getter) => assert_eq!(getter(), 20.0),
                Prop::Static(_) => panic!("ReadSignal(Memo) should convert into Prop::Reactive"),
            }
            match (move || sig.get() + 1.0).into_prop() {
                Prop::Reactive(getter) => assert_eq!(getter(), 11.0),
                Prop::Static(_) => panic!("Closure should convert into Prop::Reactive"),
            }
        });
    }
}
