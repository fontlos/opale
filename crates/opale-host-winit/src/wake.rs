//! Cross-thread event-loop wake bridge backed by `winit::event_loop::EventLoopProxy`.

use opale_platform::wake::WakeBackend;
use winit::event_loop::EventLoopProxy;

#[derive(Clone, Copy, Debug)]
pub(crate) enum UserEvent {
    Wake,
}

#[derive(Clone)]
pub(crate) struct WinitWakeBackend {
    pub(crate) proxy: EventLoopProxy<UserEvent>,
}

impl WakeBackend for WinitWakeBackend {
    fn wake(&self) {
        // 事件循环退出后发送失败属于正常关闭路径, 直接忽略.
        let _ = self.proxy.send_event(UserEvent::Wake);
    }
}
