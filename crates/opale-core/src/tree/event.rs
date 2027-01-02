//! Hit-testing, focus traversal, hover synthesis, pointer capture, and 3-phase event dispatch.

use kurbo::{Point, RoundedRect};
use opale_platform::command::CursorIcon;
use opale_platform::event::{ElementState, LogicalKey, NamedKey, PointerId, PointerType};
use opale_platform::{HostCommand, PlatformEvent, Viewport, WindowId};
use opale_scene::ClipShape;

use super::UiTree;
use crate::context::{EventCx, EventDeliveryMeta, FocusRequest};
use crate::event::{EventPhase, UiEvent};
use crate::{NodeId, Widget};

struct DispatchCx<'a> {
    window_id: WindowId,
    viewport: &'a Viewport,
    commands: &'a mut Vec<HostCommand>,
}

impl UiTree {
    /// Find the deepest front-most node at `point` (logical window coordinates),
    /// respecting Z-order (later siblings on top) and container clip rects.
    pub fn hit_test(&self, point: Point) -> Option<NodeId> {
        self.hit_test_node(self.root, point)
    }

    /// Move keyboard focus to `target`, synthesizing `FocusOut` and `FocusIn` events.
    pub fn set_focus(
        &mut self,
        window_id: WindowId,
        viewport: &Viewport,
        target: Option<NodeId>,
        commands: &mut Vec<HostCommand>,
    ) {
        let next = target.filter(|&id| self.is_node_interactive(id));
        if self.focused == next {
            return;
        }
        let previous = self.focused;
        self.focused = next;

        let mut dcx = DispatchCx {
            window_id,
            viewport,
            commands,
        };
        if let Some(old_id) = previous {
            self.deliver_single(
                &mut dcx,
                old_id,
                old_id,
                EventPhase::Target,
                &UiEvent::FocusOut,
            );
        }
        if let Some(new_id) = next {
            self.deliver_single(
                &mut dcx,
                new_id,
                new_id,
                EventPhase::Target,
                &UiEvent::FocusIn,
            );
        }
    }

    /// Advance focus to the next (`forward = true`) or previous (`forward = false`) focusable node.
    pub fn move_focus(
        &mut self,
        window_id: WindowId,
        viewport: &Viewport,
        forward: bool,
        commands: &mut Vec<HostCommand>,
    ) -> Option<NodeId> {
        let mut focusables = std::mem::take(&mut self.scratch.focusables);
        focusables.clear();
        self.collect_focusables(self.root, &mut focusables);
        let next = if focusables.is_empty() {
            None
        } else {
            let target = match self
                .focused
                .and_then(|cur| focusables.iter().position(|&id| id == cur))
            {
                Some(idx) if forward => focusables[(idx + 1) % focusables.len()],
                Some(idx) => focusables[(idx + focusables.len() - 1) % focusables.len()],
                None if forward => focusables[0],
                None => focusables[focusables.len() - 1],
            };
            Some(target)
        };
        focusables.clear();
        self.scratch.focusables = focusables;

        if let Some(next_id) = next {
            self.set_focus(window_id, viewport, Some(next_id), commands);
        }
        next
    }

    /// Reconcile focus, pointer captures, hover path, and active cursor after patches
    /// or tree mutations that may have hidden, disabled, or removed interactive nodes.
    ///
    /// Synthesizes `FocusOut` / `PointerLeave` and updates `HostCommand::SetCursor`
    /// immediately so disabled or unmounted controls do not retain stale visual/IME state.
    pub fn reconcile_interaction(
        &mut self,
        window_id: WindowId,
        viewport: &Viewport,
        commands: &mut Vec<HostCommand>,
    ) {
        self.prune_stale_captures();

        if let Some(focused) = self.focused
            && !self.is_node_interactive(focused)
        {
            self.set_focus(window_id, viewport, None, commands);
        }

        // 沿 hovered_path 自顶向下 O(D) 单趟校验可见/启用态, 避免每节点回溯根的 O(D^2) 遍历.
        let mut first_invalid = None;
        for (idx, &id) in self.hovered_path.iter().enumerate() {
            if !self.is_own_node_interactive(id) {
                first_invalid = Some(idx);
                break;
            }
        }
        if let Some(idx) = first_invalid {
            let left = self.hovered_path.split_off(idx);
            let leave_event = UiEvent::PointerLeave {
                pointer: PointerId::PRIMARY,
                pointer_type: PointerType::Mouse,
            };
            let mut dcx = DispatchCx {
                window_id,
                viewport,
                commands,
            };
            for id in left.into_iter().rev() {
                if self.nodes.contains(id) {
                    self.deliver_single(&mut dcx, id, id, EventPhase::Target, &leave_event);
                }
            }
        }

        if !self.pointer_captures.contains_key(&PointerId::PRIMARY) {
            self.sync_cursor(window_id, commands);
        }
    }

    pub(crate) fn prune_stale_captures(&mut self) {
        if self.pointer_captures.is_empty() {
            return;
        }
        let stale: Vec<PointerId> = self
            .pointer_captures
            .iter()
            .filter_map(|(&ptr, &target)| (!self.is_node_interactive(target)).then_some(ptr))
            .collect();
        for ptr in stale {
            self.pointer_captures.remove(&ptr);
        }
    }

    pub(crate) fn is_ancestor(&self, ancestor: NodeId, descendant: NodeId) -> bool {
        let mut cursor = Some(descendant);
        while let Some(id) = cursor {
            if id == ancestor {
                return true;
            }
            cursor = self.nodes.get(id).and_then(|node| node.parent);
        }
        false
    }

    fn is_own_node_interactive(&self, id: NodeId) -> bool {
        let Some(node) = self.nodes.get(id) else {
            return false;
        };
        !node
            .widget
            .as_deref()
            .is_some_and(|w| !w.is_visible() || w.is_disabled())
    }

    fn resolve_pointer_target(&self, pointer: PointerId, position: Point) -> Option<NodeId> {
        self.pointer_captures
            .get(&pointer)
            .copied()
            .filter(|&id| self.is_node_interactive(id))
            .or_else(|| self.hit_test(position))
    }

    fn resolve_focus_target(&self) -> NodeId {
        self.focused
            .filter(|&id| self.is_node_interactive(id))
            .unwrap_or(self.root)
    }

    /// Dispatch a normalized [`PlatformEvent`] through hit-testing, capture, focus,
    /// hover synthesis, and Capture -> Target -> Bubble propagation.
    ///
    /// Returns `true` if any widget marked the event handled.
    pub fn dispatch_event(
        &mut self,
        window_id: WindowId,
        viewport: Viewport,
        event: &PlatformEvent,
        commands: &mut Vec<HostCommand>,
    ) -> bool {
        // 路由新事件前先同步未落地滚动变换并立即对账焦点, 悬停与光标状态.
        self.sync_world_origins_if_needed();
        self.reconcile_interaction(window_id, &viewport, commands);

        let handled = match event {
            PlatformEvent::PointerMove {
                pointer,
                pointer_type,
                position,
                modifiers,
                ..
            } => {
                let target = self.resolve_pointer_target(*pointer, *position);

                if *pointer == PointerId::PRIMARY {
                    self.update_hover_path(
                        window_id,
                        &viewport,
                        *pointer,
                        *pointer_type,
                        target,
                        commands,
                    );
                }

                let Some(target) = target else {
                    return false;
                };
                let ui_event = UiEvent::PointerMove {
                    pointer: *pointer,
                    pointer_type: *pointer_type,
                    position: *position,
                    modifiers: *modifiers,
                };
                self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
            }
            PlatformEvent::PointerDown {
                pointer,
                pointer_type,
                button,
                position,
                modifiers,
                ..
            } => {
                // 新一次按下开启独立手势, 清理可能因窗口外丢失 PointerUp 遗留的旧捕获后再执行命中测试.
                self.pointer_captures.remove(pointer);
                let prev_focused = self.focused;
                let target = self.hit_test(*position);
                let Some(target) = target else {
                    if prev_focused.is_some() {
                        self.set_focus(window_id, &viewport, None, commands);
                    }
                    return false;
                };
                let ui_event = UiEvent::PointerDown {
                    pointer: *pointer,
                    pointer_type: *pointer_type,
                    button: *button,
                    position: *position,
                    modifiers: *modifiers,
                };
                let handled =
                    self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands);
                // 若点击落在当前焦点节点子树之外且目标未主动接管焦点, 自动清除旧焦点 (触发 FocusOut).
                if let Some(prev) = prev_focused
                    && self.focused == Some(prev)
                    && !self.is_ancestor(prev, target)
                {
                    self.set_focus(window_id, &viewport, None, commands);
                }
                handled
            }
            PlatformEvent::PointerUp {
                pointer,
                pointer_type,
                button,
                position,
                modifiers,
                ..
            } => {
                let target = self.resolve_pointer_target(*pointer, *position);
                let handled = if let Some(target) = target {
                    let ui_event = UiEvent::PointerUp {
                        pointer: *pointer,
                        pointer_type: *pointer_type,
                        button: *button,
                        position: *position,
                        modifiers: *modifiers,
                    };
                    self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
                } else {
                    false
                };
                // 抬起后自动释放该指针捕获, 防止出现永久卡死捕获状态.
                self.pointer_captures.remove(pointer);
                // 释放主指针捕获后按抬起坐标刷新悬停路径与光标, 解决拖出松开残留 Hover/Pointer 问题.
                if *pointer == PointerId::PRIMARY {
                    let next_hover = self.hit_test(*position);
                    self.update_hover_path(
                        window_id,
                        &viewport,
                        *pointer,
                        *pointer_type,
                        next_hover,
                        commands,
                    );
                    self.sync_cursor(window_id, commands);
                }
                handled
            }
            PlatformEvent::PointerLeave {
                pointer,
                pointer_type,
                ..
            } => {
                if *pointer == PointerId::PRIMARY {
                    self.update_hover_path(
                        window_id,
                        &viewport,
                        *pointer,
                        *pointer_type,
                        None,
                        commands,
                    );
                }
                false
            }
            PlatformEvent::Scroll {
                position,
                delta,
                modifiers,
                ..
            } => {
                let Some(target) = self.hit_test(*position) else {
                    return false;
                };
                let ui_event = UiEvent::Scroll {
                    position: *position,
                    delta: *delta,
                    modifiers: *modifiers,
                };
                self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
            }
            PlatformEvent::PinchZoom {
                position,
                delta,
                modifiers,
                ..
            } => {
                let Some(target) = self.hit_test(*position) else {
                    return false;
                };
                let ui_event = UiEvent::PinchZoom {
                    position: *position,
                    delta: *delta,
                    modifiers: *modifiers,
                };
                self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
            }
            PlatformEvent::KeyInput {
                event: key_event, ..
            } => {
                let target = self.resolve_focus_target();
                let ui_event = UiEvent::KeyInput(key_event.clone());
                let handled =
                    self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands);

                // 未被组件消费的 Tab / Shift+Tab 自动触发焦点切换.
                if !handled
                    && key_event.state == ElementState::Pressed
                    && key_event.logical_key == LogicalKey::Named(NamedKey::Tab)
                    && !key_event.modifiers.control
                    && !key_event.modifiers.alt
                    && !key_event.modifiers.meta
                {
                    let forward = !key_event.modifiers.shift;
                    return self
                        .move_focus(window_id, &viewport, forward, commands)
                        .is_some();
                }
                handled
            }
            PlatformEvent::Ime { event: ime, .. } => {
                let target = self.resolve_focus_target();
                let ui_event = UiEvent::Ime(ime.clone());
                self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands)
            }
            PlatformEvent::WindowFocused { focused, .. } => {
                let ui_event = UiEvent::WindowFocused(*focused);
                let target = self.resolve_focus_target();
                let mut handled = false;
                if !focused {
                    // 窗口失焦时释放全部指针捕获并通知被捕获节点 (含非可聚焦按压态控件).
                    let captured: Vec<NodeId> = std::mem::take(&mut self.pointer_captures)
                        .into_values()
                        .collect();
                    let mut notified = Vec::new();
                    let mut dcx = DispatchCx {
                        window_id,
                        viewport: &viewport,
                        commands,
                    };
                    for cap_id in captured {
                        if self.nodes.contains(cap_id)
                            && !self.is_ancestor(cap_id, target)
                            && !notified.contains(&cap_id)
                        {
                            notified.push(cap_id);
                            let (cap_handled, _) = self.deliver_single(
                                &mut dcx,
                                cap_id,
                                cap_id,
                                EventPhase::Target,
                                &ui_event,
                            );
                            handled |= cap_handled;
                        }
                    }
                    self.sync_cursor(window_id, commands);
                }
                handled |=
                    self.dispatch_to_target(window_id, &viewport, target, &ui_event, commands);
                handled
            }
            _ => false,
        };
        // 若事件中控件修改了滚动/子偏移 (DirtyFlags::TRANSFORM), 立即同步世界坐标以保证紧邻查询与命中准确.
        self.sync_world_origins_if_needed();
        handled
    }

    fn hit_test_node(&self, id: NodeId, point: Point) -> Option<NodeId> {
        let node = self.nodes.get(id)?;
        let bounds = node.world_rect();
        let widget = node.widget.as_deref()?;

        // 不可见或已禁用节点剪枝整棵子树, 防止隐藏/禁用控件响应指针命中.
        if !widget.is_visible() || widget.is_disabled() {
            return None;
        }

        // 若容器定义了裁切形状且落点在裁切外, 直接剪枝整棵子树.
        if let Some(clip) = widget.clip_shape(bounds)
            && !clip_shape_contains(clip, point)
        {
            return None;
        }

        // 按绘制逆序 (后画的在最上层) 优先检测子节点.
        for &child in node.children.iter().rev() {
            if let Some(hit) = self.hit_test_node(child, point) {
                return Some(hit);
            }
        }

        if widget.hit_test(bounds, point) {
            Some(id)
        } else {
            None
        }
    }

    fn fill_ancestor_path(&self, target: NodeId, out: &mut Vec<NodeId>) {
        out.clear();
        let mut cursor = Some(target);
        while let Some(id) = cursor {
            out.push(id);
            cursor = self.nodes.get(id).and_then(|node| node.parent);
        }
        out.reverse();
    }

    fn collect_focusables(&self, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if node
            .widget
            .as_deref()
            .is_some_and(|w| !w.is_visible() || w.is_disabled())
        {
            return;
        }
        if node.widget.as_deref().is_some_and(Widget::focusable) {
            out.push(id);
        }
        for &child in &node.children {
            self.collect_focusables(child, out);
        }
    }

    fn update_hover_path(
        &mut self,
        window_id: WindowId,
        viewport: &Viewport,
        pointer: PointerId,
        pointer_type: PointerType,
        target: Option<NodeId>,
        commands: &mut Vec<HostCommand>,
    ) {
        // 双缓冲复用 hover 路径 Vec: 悬停路径未变或切换时均稳态零堆分配.
        let mut next_path = std::mem::take(&mut self.scratch.hover_path);
        if let Some(id) = target {
            self.fill_ancestor_path(id, &mut next_path);
        } else {
            next_path.clear();
        }
        if self.hovered_path == next_path {
            next_path.clear();
            self.scratch.hover_path = next_path;
            return;
        }

        let common_prefix = self
            .hovered_path
            .iter()
            .zip(next_path.iter())
            .take_while(|(a, b)| a == b)
            .count();

        let mut old_path = std::mem::replace(&mut self.hovered_path, next_path);
        let new_len = self.hovered_path.len();

        // 离开事件按自底向上顺序派发, 进入事件按自顶向下顺序派发.
        let mut dcx = DispatchCx {
            window_id,
            viewport,
            commands,
        };
        let leave_event = UiEvent::PointerLeave {
            pointer,
            pointer_type,
        };
        for &id in old_path[common_prefix..].iter().rev() {
            self.deliver_single(&mut dcx, id, id, EventPhase::Target, &leave_event);
        }

        let enter_event = UiEvent::PointerEnter {
            pointer,
            pointer_type,
        };
        for idx in common_prefix..new_len {
            let Some(&id) = self.hovered_path.get(idx) else {
                break;
            };
            self.deliver_single(&mut dcx, id, id, EventPhase::Target, &enter_event);
        }

        old_path.clear();
        self.scratch.hover_path = old_path;

        if !self.pointer_captures.contains_key(&PointerId::PRIMARY) {
            self.sync_cursor(window_id, commands);
        }
    }

    fn resolve_hover_cursor(&self) -> CursorIcon {
        // 沿 hovered_path 自顶向下 O(D) 扫描有效交互前缀并取最深自定义光标, 否则回退 Default.
        let mut cursor = CursorIcon::Default;
        for &id in &self.hovered_path {
            if !self.is_own_node_interactive(id) {
                break;
            }
            if let Some(custom) = self
                .nodes
                .get(id)
                .and_then(|node| node.widget.as_deref())
                .and_then(Widget::cursor)
            {
                cursor = custom;
            }
        }
        cursor
    }

    fn sync_cursor(&mut self, window_id: WindowId, commands: &mut Vec<HostCommand>) {
        let desired = self.resolve_hover_cursor();
        if desired != self.active_cursor {
            self.active_cursor = desired;
            commands.push(HostCommand::SetCursor {
                window: window_id,
                cursor: desired,
            });
        }
    }

    fn dispatch_to_target(
        &mut self,
        window_id: WindowId,
        viewport: &Viewport,
        target: NodeId,
        event: &UiEvent,
        commands: &mut Vec<HostCommand>,
    ) -> bool {
        let mut path = std::mem::take(&mut self.scratch.dispatch_path);
        self.fill_ancestor_path(target, &mut path);
        if path.is_empty() {
            self.scratch.dispatch_path = path;
            return false;
        }

        let mut dcx = DispatchCx {
            window_id,
            viewport,
            commands,
        };
        let mut handled = false;
        let last_idx = path.len() - 1;

        // 阶段 1: Capture (根 -> target 父节点).
        let mut stopped = false;
        for &node_id in &path[..last_idx] {
            let (node_handled, stop) =
                self.deliver_single(&mut dcx, node_id, target, EventPhase::Capture, event);
            handled |= node_handled;
            if stop {
                stopped = true;
                break;
            }
        }

        // 阶段 2: Target.
        if !stopped {
            let (target_handled, stop) =
                self.deliver_single(&mut dcx, target, target, EventPhase::Target, event);
            handled |= target_handled;
            stopped = stop;
        }

        // 阶段 3: Bubble (target 父节点 -> 根).
        if !stopped {
            for &node_id in path[..last_idx].iter().rev() {
                let (node_handled, stop) =
                    self.deliver_single(&mut dcx, node_id, target, EventPhase::Bubble, event);
                handled |= node_handled;
                if stop {
                    break;
                }
            }
        }

        path.clear();
        self.scratch.dispatch_path = path;
        handled
    }

    fn deliver_single(
        &mut self,
        dcx: &mut DispatchCx<'_>,
        node_id: NodeId,
        target: NodeId,
        phase: EventPhase,
        event: &UiEvent,
    ) -> (bool, bool) {
        let (bounds, mut widget) = {
            let Some(node) = self.nodes.get_mut(node_id) else {
                return (false, false);
            };
            let bounds = node.world_rect();
            let Some(widget) = node.widget.take() else {
                return (false, false);
            };
            (bounds, widget)
        };

        let meta = EventDeliveryMeta {
            window_id: dcx.window_id,
            node_id,
            target,
            phase,
            bounds,
            is_focused: self.focused == Some(node_id),
            is_hovered: self.hovered_path.contains(&node_id),
        };

        let mut cx = EventCx::new(dcx.viewport, meta, dcx.commands);
        widget.event(&mut cx, event);
        let outcome = cx.into_outcome();

        if let Some(node) = self.nodes.get_mut(node_id) {
            node.widget = Some(widget);
        }

        if let Some(cursor) = outcome.cursor_override
            && cursor != self.active_cursor
        {
            self.active_cursor = cursor;
            dcx.commands.push(HostCommand::SetCursor {
                window: dcx.window_id,
                cursor,
            });
        }

        if !outcome.dirty.is_empty() {
            self.mark_dirty(node_id, outcome.dirty);
        }

        for (pointer, capture_target) in outcome.capture_requests {
            match capture_target {
                Some(id) => {
                    self.pointer_captures.insert(pointer, id);
                }
                None => {
                    self.pointer_captures.remove(&pointer);
                }
            }
        }

        match outcome.focus_request {
            Some(FocusRequest::Acquire(id)) => {
                self.set_focus(dcx.window_id, dcx.viewport, Some(id), dcx.commands);
            }
            Some(FocusRequest::ReleaseIfOwned(id)) if self.focused == Some(id) => {
                self.set_focus(dcx.window_id, dcx.viewport, None, dcx.commands);
            }
            _ => {}
        }

        (outcome.handled, outcome.stop_propagation)
    }
}

fn clip_shape_contains(clip: ClipShape, point: Point) -> bool {
    match clip {
        ClipShape::None => true,
        ClipShape::Rect(rect) => rect.contains(point),
        ClipShape::RoundedRect(rrect) => point_in_rounded_rect(rrect, point),
        _ => true,
    }
}

// 精确 O(1) 圆角矩形点包含判断, 兼容四角独立半径 (RoundedRect::from_rect 已完成半径夹紧).
fn point_in_rounded_rect(rrect: RoundedRect, point: Point) -> bool {
    let rect = rrect.rect();
    if !rect.contains(point) {
        return false;
    }
    let radii = rrect.radii();

    if radii.top_left > 0.0
        && point.x < rect.x0 + radii.top_left
        && point.y < rect.y0 + radii.top_left
    {
        let dx = rect.x0 + radii.top_left - point.x;
        let dy = rect.y0 + radii.top_left - point.y;
        return dx * dx + dy * dy <= radii.top_left * radii.top_left;
    }
    if radii.top_right > 0.0
        && point.x > rect.x1 - radii.top_right
        && point.y < rect.y0 + radii.top_right
    {
        let dx = point.x - (rect.x1 - radii.top_right);
        let dy = rect.y0 + radii.top_right - point.y;
        return dx * dx + dy * dy <= radii.top_right * radii.top_right;
    }
    if radii.bottom_right > 0.0
        && point.x > rect.x1 - radii.bottom_right
        && point.y > rect.y1 - radii.bottom_right
    {
        let dx = point.x - (rect.x1 - radii.bottom_right);
        let dy = point.y - (rect.y1 - radii.bottom_right);
        return dx * dx + dy * dy <= radii.bottom_right * radii.bottom_right;
    }
    if radii.bottom_left > 0.0
        && point.x < rect.x0 + radii.bottom_left
        && point.y > rect.y1 - radii.bottom_left
    {
        let dx = rect.x0 + radii.bottom_left - point.x;
        let dy = point.y - (rect.y1 - radii.bottom_left);
        return dx * dx + dy * dy <= radii.bottom_left * radii.bottom_left;
    }
    true
}
