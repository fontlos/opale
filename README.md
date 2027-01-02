<div align="center">

<img src="./assets/banner.svg" alt="Opale" width="360" />

<p>A modular, cross-platform, declarative reactive toy GUI framework in pure Rust.</p>

<p><strong>English</strong> | <a href="./README.zh-CN.md">简体中文</a></p>

</div>

> **WIP / Not Production Ready.**
>
> Requires Rust `1.100.0+` (Edition 2024).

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

```mermaid
flowchart TB
    app["App"] --> opale["opale"]

    opale --> ui
    opale -. "optional features" .-> backends

    subgraph ui ["Declarative UI"]
        direction LR
        view["opale-view"] --> theme["opale-theme"]
    end

    subgraph runtime ["Headless Engine and Runtimes"]
        direction LR
        core["opale-core"]
        reactive["opale-reactive"]
        async_rt["opale-async"]
    end

    subgraph backends ["Pluggable Backends"]
        direction LR
        winit["opale-host-winit"]
        cpu["opale-render-vello-cpu"]
        parley["opale-text-parley"]
    end

    subgraph contracts ["Contracts and IR"]
        direction LR
        platform["opale-platform"]
        scene["opale-scene"]
        render["opale-render"]
        text_c["opale-text"]
    end

    ui --> runtime
    runtime --> contracts
    backends --> contracts
```

| Crate | Role |
| --- | --- |
| `opale` | Thin composition root (`App<H, R>`), optional backend features (`host-winit`, `render-vello-cpu`, `text-parley`), and facade re-exports |
| `opale-platform` | Platform & host contracts (`WindowId`, `PlatformEvent`, `HostCommand`, `Host`, `HostHandler`, `WakeHandle`) |
| `opale-scene` | `Send + Sync` display list IR (`Scene`, `SceneFragment`, `DrawOp`, `ImageQuality`, colors) |
| `opale-render` | Pluggable `Renderer` trait, window/offscreen targets, `NoopRenderer`, and resource registry |
| `opale-text` | Pure typography descriptors and pluggable `TextSystem` / `TextHitTest` contract (`NoopTextSystem`) |
| `opale-text-parley` | Pluggable `parley` + `fontique` text shaping, font discovery, and caret/hit-test backend (`ParleyTextSystem`) |
| `opale-theme` | Pure-data three-layer theme system (`ColorToken`/`Elevation`, `LinearGradient`, `ComponentThemes`, `ThemeExtension`, `ThemeDiff`) |
| `opale-view` | Headless declarative `View` layer, reactive props, zero-effect scoped theming, styling traits, and built-in controls |
| `opale-reactive` | Zero-dependency push-pull reactive runtime (`Signal`, `Memo`, `Effect`, scopes) |
| `opale-async` | UI-thread local executor, timers, cross-thread `SignalSender`, `Resource`, `Action` |
| `opale-core` | Pure headless retained `UiTree`, incremental layout, viewport culling, partial damage, events, and semantics |
| `opale-host-winit` | Pluggable `winit` host (`WinitHost`), multi-window lifecycle, and timer queue |
| `opale-render-vello-cpu` | Pluggable CPU rasterizer (`vello_cpu` + `softbuffer` + partial damage + offscreen readback) |

## License

MIT
