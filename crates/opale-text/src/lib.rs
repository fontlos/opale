//! Pure-data typography descriptors and pluggable text shaping contract for Opale.
//!
//! `opale-text` intentionally has zero dependency on any concrete shaping or font
//! discovery engine (`parley`, `fontique`, `cosmic-text`, or OS text APIs), so
//! pure-data crates (`opale-theme`) and headless declarative views (`opale-view`)
//! stay completely backend-agnostic. Concrete backends such as `opale-text-parley`
//! implement [`TextSystem`] and [`TextHitTest`].

mod layout;
mod style;
mod system;

#[cfg(test)]
mod tests;

pub use layout::{Affinity, LineMetrics, ShapedRun, TextHitTest, TextLayout, TextPosition};
pub use style::{FontFamily, FontStyle, FontWeight, LineHeight, TextAlign, TextStyle};
pub use system::{NoopTextSystem, TextSystem};
