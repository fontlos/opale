//! Built-in declarative views, shared box styling, outer modifiers (`ViewExt`),
//! interactive `Button`, layout builders, and dynamic `Show` / `ForEach` control flow.

mod button;
mod container;
mod control_flow;
mod ext;
mod layout;

#[cfg(test)]
mod tests;

pub use button::{Button, button};
pub use container::{Container, container, rect};
pub use control_flow::{ForEach, MatchView, Show, for_each, match_view, show};
pub use ext::ViewExt;
pub use layout::{FlexView, StackView, column, row, spacer, stack};
