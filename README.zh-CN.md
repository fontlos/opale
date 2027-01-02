<div align="center">

<img src="./assets/banner.svg" alt="Opale" width="360" />

<p>基于纯 Rust 的模块化, 跨平台, 声明式细粒度反应式玩具 GUI 框架.</p>

<p><a href="./README.md">English</a> | <strong>简体中文</strong></p>

</div>

> **WIP / 尚未达到生产可用状态.**
>
> 需要 Rust `1.100.0+` (Edition 2024).

## 特性

- 无 VDOM 的细粒度反应式
- 零过程宏 DSL
- 零 `unsafe`
- 可插拔宿主与渲染后端
- UI 线程异步运行时
- 内置常用基础能力

## 示例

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

更多示例见 `examples`

## Workspace Crates

```mermaid
flowchart TB
    app["应用"] --> opale["opale"]

    opale --> ui
    opale -. "可选特性" .-> backends

    subgraph ui ["声明式 UI 层"]
        direction LR
        view["opale-view"] --> theme["opale-theme"]
    end

    subgraph runtime ["无头引擎与运行时"]
        direction LR
        core["opale-core"]
        reactive["opale-reactive"]
        async_rt["opale-async"]
    end

    subgraph backends ["可插拔后端"]
        direction LR
        winit["opale-host-winit"]
        cpu["opale-render-vello-cpu"]
        parley["opale-text-parley"]
    end

    subgraph contracts ["底层抽象与 IR"]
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

| Crate | 职责 |
| --- | --- |
| `opale` | 薄组合根 (`App<H, R>`), 可选后端特性 (`host-winit`, `render-vello-cpu`, `text-parley`) 与门面重导出 |
| `opale-platform` | 平台与宿主契约 (`WindowId`, `PlatformEvent`, `HostCommand`, `Host`, `HostHandler`, `WakeHandle`) |
| `opale-scene` | `Send + Sync` 显示列表 IR (`Scene`, `SceneFragment`, `DrawOp`, `ImageQuality`, 颜色) |
| `opale-render` | 可插拔 `Renderer` Trait, 窗口/离屏渲染目标, `NoopRenderer` 与资源注册表 |
| `opale-text` | 纯数据排版样式与可插拔 `TextSystem` / `TextHitTest` 契约 (`NoopTextSystem`) |
| `opale-text-parley` | 可插拔 `parley` + `fontique` 文本排版, 字体发现与光标/命中查询后端 (`ParleyTextSystem`) |
| `opale-theme` | 纯数据三层主题系统 (`ColorToken`/`Elevation`, `LinearGradient`, `ComponentThemes`, `ThemeExtension`, `ThemeDiff`) |
| `opale-view` | 纯无头声明式 `View` 层, 响应式属性, 零 Effect 作用域主题, 样式 Trait 与内置控件 |
| `opale-reactive` | 零依赖 Push-Pull 反应式运行时 (`Signal`, `Memo`, `Effect`, 作用域) |
| `opale-async` | UI 线程本地执行器, 定时器, 跨线程 `SignalSender`, `Resource`, `Action` |
| `opale-core` | 纯无头保留树 `UiTree`, 增量布局, 视口剔除, 局部脏区, 事件管线与语义树 |
| `opale-host-winit` | 可插拔 `winit` 宿主 (`WinitHost`), 多窗口生命周期与定时器队列 |
| `opale-render-vello-cpu` | 可插拔 CPU 光栅化后端 (`vello_cpu` + `softbuffer` + 局部重绘 + 离屏像素回读) |

## 许可证

MIT
