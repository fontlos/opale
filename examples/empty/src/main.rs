//! An empty example with a padded rounded rectangle.

use opale::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut tree = UiTree::new(Clear::new(Color::from_rgb8(30, 30, 46)));
    let padded = tree
        .add_child(tree.root_id(), Padding::all(32.0))
        .ok_or("root node should exist")?;
    tree.add_child(
        padded,
        Rectangle::new(Color::from_rgb8(137, 180, 250)).with_corner_radius(16.0),
    );

    App::new()
        .with_window(
            WindowDescriptor::new()
                .with_title("Opale / empty")
                .with_size(960.0, 640.0),
        )
        .run_tree(tree)
}
