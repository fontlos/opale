//! A minimal declarative Opale window displaying an elevated typography card
//! that automatically adapts to the OS light/dark theme via `ThemeMode::System`
//! using zero-closure `ColorToken` and `Elevation` tokens.

use opale::prelude::*;
use opale::style::ThemeMode;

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
    let window_dots = row()
        .gap(8.0)
        .align_center()
        .child(
            container()
                .size(12.0, 12.0)
                .rounded(6.0)
                .background(ColorToken::Danger),
        )
        .child(
            container()
                .size(12.0, 12.0)
                .rounded(6.0)
                .background(ColorToken::Warning),
        )
        .child(
            container()
                .size(12.0, 12.0)
                .rounded(6.0)
                .background(ColorToken::Success),
        );

    let hero = column()
        .gap(8.0)
        .width(360.0)
        .padding((24.0, 22.0))
        .rounded(16.0)
        .background(ColorToken::Primary)
        .shadow(Elevation::Md)
        .child(
            label("Hello, Opale!")
                .font_size(30.0)
                .bold()
                .color(ColorToken::OnPrimary),
        )
        .child(
            label("Declarative fine-grained reactive GUI framework in pure Rust.")
                .medium()
                .color(ColorToken::OnPrimary.alpha(0.84)),
        );

    let footer = row()
        .gap(10.0)
        .align_center()
        .child(
            container()
                .padding((10.0, 5.0))
                .rounded(8.0)
                .background(ColorToken::SurfaceElevated)
                .child(label("vello_cpu backend").caption().monospace()),
        )
        .child(spacer())
        .child(label("100% safe Rust").caption().muted());

    let card = column()
        .gap(20.0)
        .stretch()
        .width(416.0)
        .padding(28.0)
        .background(ColorToken::Surface)
        .rounded(24.0)
        .border(1.0, ColorToken::Border)
        .shadow(Elevation::Lg)
        .child(window_dots)
        .child(hero)
        .child(footer);

    container().align_center().child(card)
}
