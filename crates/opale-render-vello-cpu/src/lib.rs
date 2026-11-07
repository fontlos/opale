//! A CPU renderer backed by `vello_cpu` and `softbuffer`.

mod pixel;
mod renderer;
mod replay;
mod surface;

#[cfg(test)]
mod tests;

pub use renderer::CpuRenderer;
