//! An empty example

use opale::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    App::new()
        .with_window(
            WindowConfig::new()
                .with_title("Opale / empty")
                .with_size(960.0, 640.0),
        )
        .run(Clear::new(Color::from_rgb8(30, 30, 46)))
}
