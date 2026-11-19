//! Built-in declarative views, reactive `Container`, `Button`, layout builders,
//! and dynamic `Show` / `ForEach` control flow.

mod button;
mod container;
mod control_flow;
mod layout;

#[cfg(test)]
mod tests;

pub use button::{Button, button};
pub use container::{Container, container, rect};
pub use control_flow::{ForEach, Show, for_each, show};
pub use layout::{
    FlexView, StackView, align, clip, column, expanded, padding, row, sized_box, spacer, stack,
};
