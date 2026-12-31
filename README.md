<div align="center">

<img src="./assets/banner.svg" alt="Opale" width="360" />

<p>A modular, cross-platform, declarative reactive toy GUI framework in pure Rust.</p>

<p><strong>English</strong> | <a href="./README.zh-CN.md">简体中文</a></p>

</div>

> **WIP / Not Production Ready.**
>
> Requires Rust `1.96.0+` (Edition 2024).

## Features

- Fine-grained reactivity without VDOM
- Zero-macro DSL
- No `unsafe`
- Pluggable host & renderer
- UI-thread async
- Built-in essentials

## Example

```rust
use opale::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    App::new().run(counter)
}

fn counter() -> impl View {
    let mut count = create_signal(0_i32);

    container().align_center().child(
        column()
            .gap(12.0)
            .align_center()
            .child(label(move || format!("Count: {}", count.get())).font_size(24.0))
            .child(
                row()
                    .gap(8.0)
                    .child(button(label("- 1")).on_click(move || count -= 1))
                    .child(button(label("+ 1")).on_click(move || count += 1)),
            ),
    )
}
```

More see `examples`

## Workspace Crates

| Crate | Role |
| --- | --- |
| `opale` | Top-level facade, `App` driver, declarative view DSL, and theming |
| `opale-platform` | Platform contracts (`WindowId`, `PlatformEvent`, `HostCommand`, `WakeHandle`) |
| `opale-scene` | `Send + Sync` display list IR (`Scene`, `SceneFragment`, `DrawOp`, colors) |
| `opale-render` | Renderer trait, window/offscreen targets, and resource registry |
| `opale-text` | Text shaping, font discovery, and caret/hit-test queries (`parley`) |
| `opale-reactive` | Zero-dependency push-pull reactive runtime (`Signal`, `Memo`, `Effect`, scopes) |
| `opale-async` | UI-thread local executor, timers, cross-thread `SignalSender`, `Resource`, `Action` |
| `opale-core` | Pure headless retained `UiTree`, incremental layout, events, and semantics |
| `opale-host-winit` | `winit` event loop, multi-window host, and timer queue |
| `opale-render-vello-cpu` | CPU rasterizer (`vello_cpu` + `softbuffer` + offscreen readback) |

## License

MIT
