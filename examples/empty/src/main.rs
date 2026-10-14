//! An empty example with one rectangle.

use opale::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut tree = Tree::new(Clear::new(Color::from_rgb8(30, 30, 46)))
        .with_root_style(LayoutStyle::fill().padding(32.0));
    tree.add_child(
        tree.root_id(),
        Rectangle::new(Color::from_rgb8(137, 180, 250)).with_corner_radius(16.0),
        LayoutStyle::new()
            .width(Dimension::percent(1.0))
            .height(Dimension::percent(1.0)),
    );

    App::new()
        .with_window(
            WindowConfig::new()
                .with_title("Opale / empty")
                .with_size(960.0, 640.0),
        )
        .run_tree(tree)
}
