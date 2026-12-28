//! A minimal declarative Opale window displaying an elevated typography card
//! that automatically adapts to the OS light/dark theme via `ThemeMode::System`.

use opale::prelude::*;
use opale::style::{BoxShadow, ThemeMode, use_theme};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    App::new()
        .with_theme_mode(ThemeMode::System)
        .with_window(
            WindowDescriptor::new()
                .with_title("Opale / empty")
                .with_size(840.0, 560.0),
        )
        .run(empty_card)
}

fn empty_card() -> impl View {
    let theme = use_theme();

    let window_dots = row()
        .gap(8.0)
        .align_center()
        .child(
            rect()
                .size(12.0, 12.0)
                .rounded(6.0)
                .background(move || theme.with(|t| t.colors.danger)),
        )
        .child(
            rect()
                .size(12.0, 12.0)
                .rounded(6.0)
                .background(move || theme.with(|t| t.colors.warning)),
        )
        .child(
            rect()
                .size(12.0, 12.0)
                .rounded(6.0)
                .background(move || theme.with(|t| t.colors.success)),
        );

    let hero = column()
        .gap(8.0)
        .width(360.0)
        .padding((24.0, 22.0))
        .rounded(16.0)
        .background(move || theme.with(|t| t.colors.primary))
        .shadow(move || theme.with(|t| BoxShadow::drop(0.0, 10.0, 24.0, t.colors.shadow)))
        .child(
            label("Hello, Opale!")
                .font_size(30.0)
                .bold()
                .color(move || theme.with(|t| t.colors.on_primary)),
        )
        .child(
            label("Declarative fine-grained reactive GUI framework in pure Rust.")
                .font_size(14.0)
                .medium()
                .color(move || theme.with(|t| t.colors.on_primary.with_alpha(0.84))),
        );

    let footer = row()
        .gap(10.0)
        .align_center()
        .child(
            container()
                .padding((10.0, 5.0))
                .rounded(8.0)
                .background(move || theme.with(|t| t.colors.surface_elevated))
                .child(label("vello_cpu backend").font_size(12.0).monospace()),
        )
        .child(spacer())
        .child(
            label("100% safe Rust")
                .font_size(12.0)
                .color(move || theme.with(|t| t.colors.text_muted)),
        );

    let card = column()
        .gap(20.0)
        .stretch()
        .width(416.0)
        .padding(28.0)
        .background(move || theme.with(|t| t.colors.surface))
        .rounded(24.0)
        .border(1.0, move || theme.with(|t| t.colors.border))
        .shadow(move || theme.with(|t| BoxShadow::drop(0.0, 20.0, 40.0, t.colors.shadow)))
        .child(window_dots)
        .child(hero)
        .child(footer);

    container()
        .background(move || theme.with(|t| t.colors.backdrop))
        .align_center()
        .child(card)
}
