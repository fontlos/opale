//! Accessibility semantic roles and metadata attached to `UiTree` nodes.

/// Semantic UI role exposed to future accessibility adapters (such as AccessKit).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Role {
    /// Generic non-semantic container or layout node.
    #[default]
    Generic,
    /// Top-level window root.
    Window,
    /// Interactive button triggering an action.
    Button,
    /// Static text label.
    Label,
    /// Editable text input field.
    TextInput,
    /// Boolean toggle or checkbox.
    Checkbox,
    /// Two-state on/off toggle switch.
    Switch,
    /// Numeric range slider.
    Slider,
    /// List container.
    List,
    /// Individual item inside a list.
    ListItem,
    /// Visual image element.
    Image,
    /// Scrollable viewport container.
    ScrollView,
}

/// Accessibility properties stored on a node in [`UiTree`](crate::UiTree).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Semantics {
    /// Semantic role of the node.
    pub role: Role,
    /// Accessible name or label announced by screen readers.
    pub label: Option<String>,
    /// Current textual value (e.g. input text or slider readout).
    pub value: Option<String>,
    /// Whether the control is currently disabled.
    pub disabled: bool,
    /// Whether the node can participate in assistive focus navigation.
    pub focusable: bool,
}

impl Semantics {
    /// Create semantics with an explicit [`Role`].
    pub fn new(role: Role) -> Self {
        Self {
            role,
            ..Self::default()
        }
    }

    /// Attach an accessible label.
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Attach an accessible value string.
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// Set whether this node is disabled.
    pub const fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Set whether this node is focusable.
    pub const fn with_focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }
}
