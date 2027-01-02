//! Built-in declarative views, [`Styled`]/[`Interactive`]/[`FlexLayout`] traits,
//! outer modifiers (`ViewExt`), interactive `Button`, layout builders, and dynamic
//! `Show` / `Match` / `ForEach` control flow.

mod button;
mod checkbox;
mod container;
mod control_flow;
mod ext;
mod for_each;
mod label;
mod layout;
mod scroll_view;
mod slider;
mod styled;
mod switch;
mod text_area;
mod text_edit;
mod text_input;

#[cfg(test)]
mod tests;

pub use button::{Button, ButtonVariant, button};
pub use checkbox::{Checkbox, checkbox};
pub use container::{Container, container};
pub use control_flow::{Match, Show, match_view, show};
pub use ext::ViewExt;
pub use for_each::{ForEach, for_each};
pub use label::{Label, label};
pub use layout::{Flex, FlexLayout, Stack, Wrap, column, row, spacer, stack, wrap};
pub use scroll_view::{ScrollAxis, ScrollView, scroll_view};
pub use slider::{Slider, slider};
pub use styled::{Interactive, Styled};
pub use switch::{Switch, switch};
pub use text_area::{TextArea, text_area};
pub use text_input::{TextInput, text_input};
