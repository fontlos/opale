//! Opale, a reactive GUI framework.
//!
//! This crate is the public facade.

pub use opale_core::{Size, WindowConfig};

/// The application entry point.
pub struct App {
    window: WindowConfig,
}

impl App {
    /// Create a new application with a default window.
    pub fn new() -> Self {
        Self {
            window: WindowConfig::default(),
        }
    }

    /// Replace the window configuration.
    pub fn with_window(mut self, window: WindowConfig) -> Self {
        self.window = window;
        self
    }

    /// Open the configured window and run until it is closed.
    pub fn run(self) -> Result<(), Box<dyn std::error::Error>> {
        opale_runner_winit::run(self.window)
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}
