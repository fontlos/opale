//! A minimal declarative Opale window displaying an elevated card.

use opale::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backdrop = Color::from_rgb8(24, 24, 37);
    let surface = Color::from_rgb8(30, 30, 46);
    let border = Color::from_rgb8(49, 50, 68);
    let accent = Color::from_rgb8(137, 180, 250);
    let accent_soft = Color::from_rgb8(116, 199, 236);

    App::new()
        .with_window(
            WindowDescriptor::new()
                .with_title("Opale / empty")
                .with_size(840.0, 560.0),
        )
        .run_view(move |_scope| {
            container(
                container(
                    column((
                        row((
                            box_view()
                                .size(12.0, 12.0)
                                .corner_radius(6.0)
                                .background(Color::from_rgb8(243, 139, 168)),
                            box_view()
                                .size(12.0, 12.0)
                                .corner_radius(6.0)
                                .background(Color::from_rgb8(249, 226, 175)),
                            box_view()
                                .size(12.0, 12.0)
                                .corner_radius(6.0)
                                .background(Color::from_rgb8(166, 227, 161)),
                        ))
                        .gap(8.0),
                        box_view()
                            .size(320.0, 140.0)
                            .corner_radius(16.0)
                            .background(accent)
                            .shadow(BoxShadow::new(
                                Vec2::new(0.0, 10.0),
                                24.0,
                                Color::from_rgba8(137, 180, 250, 70),
                            )),
                        row((
                            box_view()
                                .size(140.0, 14.0)
                                .corner_radius(7.0)
                                .background(accent_soft),
                            box_view()
                                .size(84.0, 14.0)
                                .corner_radius(7.0)
                                .background(border),
                        ))
                        .gap(12.0),
                    ))
                    .gap(20.0),
                )
                .background(surface)
                .corner_radius(24.0)
                .border(1.0, border)
                .padding(28.0)
                .shadow(BoxShadow::new(
                    Vec2::new(0.0, 20.0),
                    40.0,
                    Color::from_rgba8(0, 0, 0, 130),
                )),
            )
            .background(backdrop)
            .align(Alignment::CENTER)
        })
}
