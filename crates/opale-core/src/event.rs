//! UI-level dispatched events and three-phase propagation descriptors.

use kurbo::Point;
use opale_platform::event::{
    ImeEvent, KeyEvent, Modifiers, PointerButton, PointerId, PointerType, ScrollDelta,
};

/// The propagation phase of an event dispatched through the ancestor chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventPhase {
    /// Travelling top-down from root toward the target's parent.
    Capture,
    /// Delivered directly to the hit-tested or focused target node.
    Target,
    /// Travelling bottom-up from the target's parent back to the root.
    Bubble,
}

/// An event delivered to widgets inside [`UiTree`](crate::UiTree).
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum UiEvent {
    /// A pointer moved to `position` (logical window coordinates).
    PointerMove {
        /// Pointer stream identifier.
        pointer: PointerId,
        /// Hardware pointer type.
        pointer_type: PointerType,
        /// Position in logical window coordinates.
        position: Point,
        /// Active keyboard modifiers.
        modifiers: Modifiers,
    },
    /// A pointer button or touch contact was pressed.
    PointerDown {
        /// Pointer stream identifier.
        pointer: PointerId,
        /// Hardware pointer type.
        pointer_type: PointerType,
        /// Button that was pressed.
        button: PointerButton,
        /// Position in logical window coordinates.
        position: Point,
        /// Active keyboard modifiers.
        modifiers: Modifiers,
    },
    /// A pointer button or touch contact was released.
    PointerUp {
        /// Pointer stream identifier.
        pointer: PointerId,
        /// Hardware pointer type.
        pointer_type: PointerType,
        /// Button that was released.
        button: PointerButton,
        /// Position in logical window coordinates.
        position: Point,
        /// Active keyboard modifiers.
        modifiers: Modifiers,
    },
    /// Synthesized when a pointer enters a node's hit path.
    PointerEnter {
        /// Pointer stream identifier.
        pointer: PointerId,
        /// Hardware pointer type.
        pointer_type: PointerType,
    },
    /// Synthesized when a pointer leaves a node's hit path or exits the window.
    PointerLeave {
        /// Pointer stream identifier.
        pointer: PointerId,
        /// Hardware pointer type.
        pointer_type: PointerType,
    },
    /// A scroll wheel or trackpad pan occurred at `position`.
    Scroll {
        /// Pointer position in logical window coordinates.
        position: Point,
        /// Scroll delta.
        delta: ScrollDelta,
        /// Active keyboard modifiers.
        modifiers: Modifiers,
    },
    /// A pinch-to-zoom gesture occurred at `position`.
    PinchZoom {
        /// Focal position in logical window coordinates.
        position: Point,
        /// Magnification delta.
        delta: f64,
        /// Active keyboard modifiers.
        modifiers: Modifiers,
    },
    /// A keyboard event routed to the focused node.
    KeyInput(KeyEvent),
    /// An IME composition event routed to the focused node.
    Ime(ImeEvent),
    /// Synthesized when a node becomes the focused node.
    FocusIn,
    /// Synthesized when a node loses keyboard focus.
    FocusOut,
    /// Window focus changed at the OS level.
    WindowFocused(bool),
}
