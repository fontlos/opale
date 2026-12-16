//! A minimal declarative Opale window displaying an elevated typography card.

use opale::color::hex;
use opale::prelude::*;
use opale::style::BoxShadow;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    App::new()
        .with_window(
            WindowDescriptor::new()
                .with_title("Opale / empty")
                .with_size(840.0, 560.0),
        )
        .run(empty_card)
}

fn empty_card() -> impl View {
    let backdrop = hex(0x181825);
    let surface = hex(0x1e1e2e);
    let border = hex(0x313244);
    let accent = hex(0x89b4fa);
    let text_primary = hex(0xcdd6f4);
    let text_muted = hex(0xa6adc8);
    let dark_fg = hex(0x11111b);

    let window_dots = row().gap(8.0).align_center().children(
        [hex(0xf38ba8), hex(0xf9e2af), hex(0xa6e3a1)]
            .map(|c| rect().size(12.0, 12.0).rounded(6.0).background(c)),
    );

    let hero = column()
        .gap(8.0)
        .width(360.0)
        .padding((24.0, 22.0))
        .rounded(16.0)
        .background(accent)
        .shadow(BoxShadow::drop(0.0, 10.0, 24.0, accent.with_alpha(0.28)))
        .child(label("Hello, Opale!").font_size(30.0).bold().color(dark_fg))
        .child(
            label("Declarative fine-grained reactive GUI framework in pure Rust.")
                .font_size(14.0)
                .medium()
                .color(dark_fg.with_alpha(0.82)),
        );

    let footer = row()
        .gap(10.0)
        .align_center()
        .child(
            container()
                .padding((10.0, 5.0))
                .rounded(8.0)
                .background(hex(0x313244))
                .child(
                    label("vello_cpu backend")
                        .font_size(12.0)
                        .monospace()
                        .color(text_primary),
                ),
        )
        .child(spacer())
        .child(label("100% safe Rust").font_size(12.0).color(text_muted));

    let card = column()
        .gap(20.0)
        .stretch()
        .width(416.0)
        .padding(28.0)
        .background(surface)
        .rounded(24.0)
        .border(1.0, border)
        .shadow(BoxShadow::drop(0.0, 20.0, 40.0, rgba(0, 0, 0, 0.5)))
        .child(window_dots)
        .child(hero)
        .child(footer);

    container().background(backdrop).align_center().child(card)
}
