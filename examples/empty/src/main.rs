//! An empty example

fn main() -> Result<(), Box<dyn std::error::Error>> {
    opale::App::new()
        .with_window(
            opale::WindowConfig::new()
                .with_title("Opale / empty")
                .with_size(960.0, 640.0),
        )
        .with_clear(opale::Color::from_rgb8(30, 30, 46))
        .run()
}
