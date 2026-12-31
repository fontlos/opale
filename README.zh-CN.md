<div align="center">

<img src="./assets/banner.svg" alt="Opale" width="360" />

<p>基于纯 Rust 的模块化, 跨平台, 声明式细粒度反应式玩具 GUI 框架.</p>

<p><a href="./README.md">English</a> | <strong>简体中文</strong></p>

</div>

> **WIP / 尚未达到生产可用状态.**
>
> 需要 Rust `1.96.0+` (Edition 2024).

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

| Crate | 职责 |
| --- | --- |
| `opale` | 顶层门面, `App` 驱动, 声明式 View DSL 与主题系统 |
| `opale-platform` | 平台契约 (`WindowId`, `PlatformEvent`, `HostCommand`, `WakeHandle`) |
| `opale-scene` | `Send + Sync` 显示列表 IR (`Scene`, `SceneFragment`, `DrawOp`, 颜色) |
| `opale-render` | 渲染器 Trait, 窗口/离屏渲染目标与资源注册表 |
| `opale-text` | 文本排版, 字体发现与光标/命中查询 (`parley`) |
| `opale-reactive` | 零依赖 Push-Pull 反应式运行时 (`Signal`, `Memo`, `Effect`, 作用域) |
| `opale-async` | UI 线程本地执行器, 定时器, 跨线程 `SignalSender`, `Resource`, `Action` |
| `opale-core` | 纯无头保留树 `UiTree`, 增量布局, 事件管线与语义树 |
| `opale-host-winit` | `winit` 事件循环, 多窗口宿主与定时器队列 |
| `opale-render-vello-cpu` | CPU 光栅化后端 (`vello_cpu` + `softbuffer` + 离屏像素回读) |

## 许可证

MIT
