//! The retained widget protocol.

// Widget 是由 UI 树拥有的长生命周期对象
// 当约束发生变化时, 引擎会调用[`layout`](Widget::layout)
// 当需要绘制一帧时, 会调用[`paint`](Widget::paint)
// 当有输入到达时, 会调用[`event`](Widget::event)
// Widget 不会在每一帧都重新创建; 内部状态会被保留

use crate::{
    Constraints, Event, EventResponse, Size,
    context::{EventCx, LayoutCx, PaintCx},
};

/// A retained UI element.
///
/// `layout` is required; `paint` and `event` default to doing nothing. All
/// methods are object-safe so the tree can store `Box<dyn Widget>`.
pub trait Widget {
    /// Compute the widget's size under `constraints`.
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size;

    /// Record drawing commands into the scene.
    fn paint(&mut self, _cx: &mut PaintCx<'_>) {}

    /// Handle an input event.
    fn event(&mut self, _cx: &mut EventCx<'_>, _event: &Event) -> EventResponse {
        EventResponse::ignored()
    }
}
