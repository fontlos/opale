//! Interactive fine-grained reactive counter and stepped meter example
//! demonstrating zero-closure `ColorToken`/`Elevation` styling, `.clip_rounded(...)`,
//! `.disabled(...)`, and `Button` variants.

use opale::layout::Alignment;
use opale::prelude::*;

const MAX_STEPS: usize = 12;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    App::new()
        .with_window(
            WindowDescriptor::new()
                .with_title("Opale / counter")
                .with_size(880.0, 580.0),
        )
        .run(counter_app)
}

fn counter_app() -> impl View {
    let count = create_signal(4_usize);

    // 仅订阅 count 信号并输出语义 ColorToken: 主题切换零重算, 无需 use_theme().
    let accent = create_memo(move || match count.get() {
        0 => ColorToken::TextDisabled,
        1..=7 => ColorToken::Primary,
        8..=11 => ColorToken::Success,
        _ => ColorToken::Warning,
    });

    let read_count = count.read_only();
    let read_accent = accent.read_only();

    let card = column()
        .gap(18.0)
        .stretch()
        .width(420.0)
        .padding(30.0)
        .background(ColorToken::Surface)
        .rounded(24.0)
        .border(1.0, ColorToken::Border)
        .shadow(Elevation::Lg)
        .child(status_bar(read_count, read_accent))
        .child(counter_readout(read_count, read_accent))
        .child(tally_strip(read_count))
        .child(progress_bar(read_count, read_accent))
        .child(controls(count));

    container().align_center().child(card)
}

// 1. 顶部状态条: 只读 ReadSignal 边界, 编译器保证绝不修改上游状态.
fn status_bar(count: ReadSignal<usize>, accent: ReadSignal<ColorToken>) -> impl View {
    row()
        .height(24.0)
        .gap(10.0)
        .align_center()
        .child(container().size(10.0, 10.0).rounded(5.0).background(accent))
        .child(
            label("COUNTER")
                .caption()
                .semibold()
                .letter_spacing(1.1)
                .muted(),
        )
        .child(spacer())
        .child(show(
            move || count.get() == MAX_STEPS,
            || {
                container()
                    .padding((8.0, 3.0))
                    .rounded(8.0)
                    .background(ColorToken::Warning)
                    .child(
                        label("MAX")
                            .font_size(11.0)
                            .bold()
                            .color(ColorToken::OnPrimary),
                    )
            },
        ))
}

// 2. 中心数字读数: 文本内容变更标 LAYOUT | PAINT, 颜色随 accent 变化仅标 PAINT.
fn counter_readout(count: ReadSignal<usize>, accent: ReadSignal<ColorToken>) -> impl View {
    row()
        .gap(10.0)
        .align_center()
        .child(
            label(move || count.get().to_string())
                .font_size(44.0)
                .bold()
                .color(accent),
        )
        .child(
            label(format!("/ {MAX_STEPS} steps"))
                .font_size(15.0)
                .medium()
                .muted(),
        )
}

// 3. 响应式进度条: 使用 clip_rounded(6.0) 精确裁切圆角内部填充, 不压盖外边框.
fn progress_bar(count: ReadSignal<usize>, accent: ReadSignal<ColorToken>) -> impl View {
    container()
        .size(360.0, 12.0)
        .rounded(6.0)
        .background(ColorToken::Backdrop)
        .border(1.0, ColorToken::Border)
        .align(Alignment::CENTER_LEFT)
        .child(
            container()
                .height(10.0)
                .width(move || (count.get() as f64 / MAX_STEPS as f64) * 358.0)
                .background(accent),
        )
        .clip_rounded(6.0)
}

// 4. 动态 keyed 计数块 (ForEach): 增减计数仅挂载/销毁变更项.
fn tally_strip(count: ReadSignal<usize>) -> impl View {
    for_each(
        move || (0..count.get()).collect::<Vec<_>>(),
        |&idx| idx,
        |idx| {
            let color = match idx {
                11.. => ColorToken::Warning,
                7..=10 => ColorToken::Success,
                _ => ColorToken::Primary,
            };
            container().size(20.0, 42.0).rounded(7.0).background(color)
        },
    )
    .horizontal()
    .gap(8.0)
    .align_center()
    .size(360.0, 66.0)
    .padding(12.0)
    .rounded(16.0)
    .background(ColorToken::Backdrop)
    .border(1.0, ColorToken::Border)
}

// 5. 底部交互按钮行 (- 1 / Reset / + 1): 边界值自动进入真实 .disabled(...) 禁用态.
fn controls(mut count: Signal<usize>) -> impl View {
    let read_count = count.read_only();

    row()
        .gap(12.0)
        .justify_center()
        .child(
            button(label("- 1"))
                .lg()
                .size(96.0, 48.0)
                .rounded(14.0)
                .aria_label("Decrement")
                .on_click(move || {
                    if count.get() > 0 {
                        count -= 1;
                    }
                })
                .disabled(move || read_count.get() == 0),
        )
        .child(
            button(label("Reset"))
                .danger()
                .lg()
                .size(96.0, 48.0)
                .rounded(14.0)
                .aria_label("Reset")
                .on_click(move || {
                    count.set_if_changed(0);
                })
                .disabled(move || read_count.get() == 0),
        )
        .child(
            button(label("+ 1").bold())
                .primary()
                .lg()
                .size(144.0, 48.0)
                .rounded(14.0)
                .aria_label("Increment")
                .on_click(move || {
                    if count.get() < MAX_STEPS {
                        count += 1;
                    }
                })
                .disabled(move || read_count.get() >= MAX_STEPS),
        )
}
