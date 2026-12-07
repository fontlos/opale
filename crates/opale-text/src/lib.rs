//! Text shaping, line layout, font discovery, and hit-testing for Opale.
//!
//! Wraps `parley` behind an Opale-owned API ([`TextSystem`], [`TextStyle`],
//! [`TextLayout`]) with no global mutable singletons and lazy font upload tracking.

mod layout;
mod style;
mod system;

#[cfg(test)]
mod tests;

pub use layout::{LineMetrics, ShapedRun, TextLayout};
pub use style::{FontFamily, FontStyle, FontWeight, LineHeight, TextAlign, TextStyle};
pub use system::TextSystem;
