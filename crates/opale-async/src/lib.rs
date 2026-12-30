//! Zero-runtime-lock-in async task executor, timers, and cross-thread signal bridge for Opale.
//!
//! `opale-async` bridges worker threads and external async runtimes (`tokio`, `smol`,
//! `std::thread`) safely back to Opale's single-threaded `!Send` [`ReactiveRuntime`](opale_reactive::ReactiveRuntime)
//! using [`WakeHandle`](opale_platform::WakeHandle) and standard [`std::task::Wake`].

mod action;
#[cfg(not(target_arch = "wasm32"))]
mod blocking;
mod executor;
mod queue;
mod resource;
mod runner;
mod runtime;
mod sender;
mod timer;

#[cfg(test)]
mod tests;

pub use action::{Action, create_action};
#[cfg(not(target_arch = "wasm32"))]
pub use blocking::{BlockingTask, spawn_blocking};
pub use executor::TaskHandle;
pub use resource::{Resource, create_resource};
pub use runtime::{AsyncRuntime, create_signal_sender, sleep, spawn_local};
pub use sender::SignalSender;
pub use timer::Sleep;
