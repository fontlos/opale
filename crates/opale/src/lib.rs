//! Opale, a reactive GUI framework.
//!
//! This crate is the public facade

// 先拉起一个基本空窗口
/// The application entry point.
pub struct App {
    _private: (),
}

impl App {
    /// Create a new application.
    pub fn new() -> Self {
        Self { _private: () }
    }

    /// Open the default window and run until it is closed.
    pub fn run(self) -> Result<(), Box<dyn std::error::Error>> {
        opale_runner_winit::run()
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}
