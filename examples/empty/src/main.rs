//! A minimal declarative Opale window displaying an elevated card.

use opale::prelude::*;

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
    let accent_soft = hex(0x74c7ec);

    let window_dots = row()
        .gap(8.0)
        .child(
            rect()
                .size(12.0, 12.0)
                .rounded(6.0)
                .background(hex(0xf38ba8)),
        )
        .child(
            rect()
                .size(12.0, 12.0)
                .rounded(6.0)
                .background(hex(0xf9e2af)),
        )
        .child(
            rect()
                .size(12.0, 12.0)
                .rounded(6.0)
                .background(hex(0xa6e3a1)),
        );

    let hero = rect()
        .size(320.0, 140.0)
        .rounded(16.0)
        .background(accent)
        .shadow(BoxShadow::drop(0.0, 10.0, 24.0, accent.with_alpha(0.28)));

    let footer = row()
        .gap(12.0)
        .child(
            rect()
                .size(140.0, 14.0)
                .rounded(7.0)
                .background(accent_soft),
        )
        .child(rect().size(84.0, 14.0).rounded(7.0).background(border));

    let card = column()
        .gap(20.0)
        .padding(28.0)
        .background(surface)
        .rounded(24.0)
        .border(1.0, border)
        .shadow(BoxShadow::drop(0.0, 20.0, 40.0, rgba(0, 0, 0, 0.5)))
        .children((window_dots, hero, footer));

    container().background(backdrop).align_center().child(card)
}
