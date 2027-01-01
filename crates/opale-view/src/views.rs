//! Built-in declarative views, [`Styled`]/[`Interactive`]/[`FlexLayout`] traits,
//! outer modifiers (`ViewExt`), interactive `Button`, layout builders, and dynamic
//! `Show` / `Match` / `ForEach` control flow.

mod button;
mod container;
mod control_flow;
mod ext;
mod for_each;
mod label;
mod layout;
mod styled;
mod text_input;

#[cfg(test)]
mod tests;

pub use button::{Button, ButtonVariant, button};
pub use container::{Container, container, rect};
pub use control_flow::{Match, Show, match_view, show};
pub use ext::ViewExt;
pub use for_each::{ForEach, for_each};
pub use label::{Label, label};
pub use layout::{Flex, FlexLayout, Stack, column, row, spacer, stack};
pub use styled::{Interactive, Styled};
pub use text_input::{TextInput, text_input};
