//! Unified static-or-reactive property conversions (`Prop<T>`, `IntoProp<T>`,
//! `IntoColorProp`, and `IntoShadowProp`).

use opale_core::layout::EdgeInsets;
use opale_reactive::{Memo, ReadSignal, Signal};
use opale_scene::{BoxShadow, Color, RoundedRectRadii};
use opale_theme::{ColorSpec, ColorToken, Elevation, LinearGradient, ShadowSpec, Theme};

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

impl_static_prop!(
    Color,
    ColorToken,
    ColorSpec,
    LinearGradient,
    BoxShadow,
    Elevation,
    ShadowSpec,
    RoundedRectRadii,
    f64,
    f32,
    bool,
    EdgeInsets,
    String,
    Theme
);

impl IntoProp<String> for &'static str {
    fn into_prop(self) -> Prop<String> {
        Prop::Static(self.to_owned())
    }
}

/// Converts a static or reactive color (`Color`, [`ColorToken`], [`ColorSpec`],
/// reactive signals, or closures returning any of them) into [`Prop<ColorSpec>`].
///
/// Static [`Color`] and [`ColorToken`] inputs produce `Prop::Static(...)` with
/// zero reactive effect allocation; themed tokens resolve against the active
/// scoped [`Theme`] during painting.
pub trait IntoColorProp {
    /// Convert `self` into a [`Prop<ColorSpec>`].
    fn into_color_prop(self) -> Prop<ColorSpec>;
}

impl IntoColorProp for Prop<ColorSpec> {
    fn into_color_prop(self) -> Prop<ColorSpec> {
        self
    }
}

impl IntoColorProp for Prop<Color> {
    fn into_color_prop(self) -> Prop<ColorSpec> {
        match self {
            Prop::Static(c) => Prop::Static(ColorSpec::Fixed(c)),
            Prop::Reactive(getter) => Prop::Reactive(Box::new(move || ColorSpec::Fixed(getter()))),
        }
    }
}

impl IntoColorProp for Color {
    fn into_color_prop(self) -> Prop<ColorSpec> {
        Prop::Static(ColorSpec::Fixed(self))
    }
}

impl IntoColorProp for ColorToken {
    fn into_color_prop(self) -> Prop<ColorSpec> {
        Prop::Static(ColorSpec::Token(self))
    }
}

impl IntoColorProp for ColorSpec {
    fn into_color_prop(self) -> Prop<ColorSpec> {
        Prop::Static(self)
    }
}

impl<U: Clone + Into<ColorSpec> + 'static> IntoColorProp for Signal<U> {
    fn into_color_prop(self) -> Prop<ColorSpec> {
        Prop::Reactive(Box::new(move || self.get().into()))
    }
}

impl<U: Clone + Into<ColorSpec> + 'static> IntoColorProp for ReadSignal<U> {
    fn into_color_prop(self) -> Prop<ColorSpec> {
        Prop::Reactive(Box::new(move || self.get().into()))
    }
}

impl<U: Clone + Into<ColorSpec> + 'static> IntoColorProp for Memo<U> {
    fn into_color_prop(self) -> Prop<ColorSpec> {
        Prop::Reactive(Box::new(move || self.get().into()))
    }
}

impl<F, U> IntoColorProp for F
where
    F: Fn() -> U + 'static,
    U: Into<ColorSpec>,
{
    fn into_color_prop(self) -> Prop<ColorSpec> {
        Prop::Reactive(Box::new(move || self().into()))
    }
}

/// Converts a static or reactive shadow ([`BoxShadow`], [`Elevation`], [`ShadowSpec`],
/// reactive signals, or closures returning any of them) into [`Prop<ShadowSpec>`].
pub trait IntoShadowProp {
    /// Convert `self` into a [`Prop<ShadowSpec>`].
    fn into_shadow_prop(self) -> Prop<ShadowSpec>;
}

impl IntoShadowProp for Prop<ShadowSpec> {
    fn into_shadow_prop(self) -> Prop<ShadowSpec> {
        self
    }
}

impl IntoShadowProp for Prop<BoxShadow> {
    fn into_shadow_prop(self) -> Prop<ShadowSpec> {
        match self {
            Prop::Static(s) => Prop::Static(ShadowSpec::Fixed(s)),
            Prop::Reactive(getter) => Prop::Reactive(Box::new(move || ShadowSpec::Fixed(getter()))),
        }
    }
}

impl IntoShadowProp for BoxShadow {
    fn into_shadow_prop(self) -> Prop<ShadowSpec> {
        Prop::Static(ShadowSpec::Fixed(self))
    }
}

impl IntoShadowProp for Elevation {
    fn into_shadow_prop(self) -> Prop<ShadowSpec> {
        Prop::Static(ShadowSpec::Token(self))
    }
}

impl IntoShadowProp for ShadowSpec {
    fn into_shadow_prop(self) -> Prop<ShadowSpec> {
        Prop::Static(self)
    }
}

impl<U: Clone + Into<ShadowSpec> + 'static> IntoShadowProp for Signal<U> {
    fn into_shadow_prop(self) -> Prop<ShadowSpec> {
        Prop::Reactive(Box::new(move || self.get().into()))
    }
}

impl<U: Clone + Into<ShadowSpec> + 'static> IntoShadowProp for ReadSignal<U> {
    fn into_shadow_prop(self) -> Prop<ShadowSpec> {
        Prop::Reactive(Box::new(move || self.get().into()))
    }
}

impl<U: Clone + Into<ShadowSpec> + 'static> IntoShadowProp for Memo<U> {
    fn into_shadow_prop(self) -> Prop<ShadowSpec> {
        Prop::Reactive(Box::new(move || self.get().into()))
    }
}

impl<F, U> IntoShadowProp for F
where
    F: Fn() -> U + 'static,
    U: Into<ShadowSpec>,
{
    fn into_shadow_prop(self) -> Prop<ShadowSpec> {
        Prop::Reactive(Box::new(move || self().into()))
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
        assert!(matches!(
            ColorToken::Surface.into_color_prop(),
            Prop::Static(ColorSpec::Token(ColorToken::Surface))
        ));
        assert!(matches!(
            Elevation::Lg.into_shadow_prop(),
            Prop::Static(ShadowSpec::Token(Elevation::Lg))
        ));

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

            let tok = rt.root_scope().create_signal(ColorToken::Primary);
            match tok.into_color_prop() {
                Prop::Reactive(getter) => {
                    assert_eq!(getter(), ColorSpec::Token(ColorToken::Primary))
                }
                Prop::Static(_) => panic!("Signal<ColorToken> should convert into Prop::Reactive"),
            }
        });
    }
}
