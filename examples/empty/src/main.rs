//! An empty example

fn main() -> Result<(), Box<dyn std::error::Error>> {
    opale::App::new()
        .with_window(
            opale::WindowConfig::new()
                .with_title("Opale / empty")
                .with_size(960.0, 640.0),
        )
        .run()
}
