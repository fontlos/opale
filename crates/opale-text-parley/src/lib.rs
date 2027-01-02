//! `parley`-backed text shaping, line layout, font discovery, and hit-testing
//! implementation for [`opale_text::TextSystem`].

mod system;

#[cfg(test)]
mod tests;

pub use system::ParleyTextSystem;
