//! Built-in declarative views, shared box styling, outer modifiers (`ViewExt`),
//! interactive `Button`, layout builders, and dynamic `Show` / `Match` / `ForEach` control flow.

mod box_style;
mod button;
mod container;
mod control_flow;
mod ext;
mod for_each;
mod label;
mod layout;
mod text_input;

#[cfg(test)]
pub(crate) mod tests;

pub use button::{Button, ButtonVariant, button};
pub use container::{Container, container, rect};
pub use control_flow::{Match, Show, match_view, show};
pub use ext::ViewExt;
pub use for_each::{ForEach, for_each};
pub use label::{Label, label};
pub use layout::{Flex, Stack, column, row, spacer, stack};
pub use text_input::{TextInput, text_input};
