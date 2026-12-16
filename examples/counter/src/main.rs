//! Interactive fine-grained reactive counter and stepped meter example.

use opale::color::hex;
use opale::layout::Alignment;
use opale::prelude::*;
use opale::style::BoxShadow;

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

    // 随计数平滑切换主题色: 蓝色 (常规) -> 翡翠绿 (高值) -> 琥珀金 (满格).
    let accent = create_memo(move || match count.get() {
        0 => hex(0x585b70),
        1..=7 => hex(0x89b4fa),
        8..=11 => hex(0xa6e3a1),
        _ => hex(0xf9e2af),
    });

    let read_count = count.read_only();
    let read_accent = accent.read_only();

    let backdrop = hex(0x181825);
    let card_bg = hex(0x1e1e2e);
    let card_border = hex(0x313244);

    let card = column()
        .gap(18.0)
        .stretch()
        .width(420.0)
        .padding(30.0)
        .background(card_bg)
        .rounded(24.0)
        .border(1.0, card_border)
        .shadow(BoxShadow::drop(0.0, 22.0, 44.0, rgba(0, 0, 0, 0.57)))
        .child(status_bar(read_count, read_accent))
        .child(counter_readout(read_count, read_accent))
        .child(tally_strip(read_count))
        .child(progress_bar(read_count, read_accent))
        .child(controls(count));

    container().background(backdrop).align_center().child(card)
}

// 1. 顶部状态条: 只读 ReadSignal 边界, 编译器保证绝不修改上游状态.
fn status_bar(count: ReadSignal<usize>, accent: ReadSignal<Color>) -> impl View {
    row()
        .height(24.0)
        .gap(10.0)
        .align_center()
        .child(rect().size(10.0, 10.0).rounded(5.0).background(accent))
        .child(
            label("COUNTER")
                .font_size(12.0)
                .semibold()
                .letter_spacing(1.1)
                .color(hex(0xa6adc8)),
        )
        .child(spacer())
        .child(show(
            move || count.get() == MAX_STEPS,
            move || {
                container()
                    .padding((8.0, 3.0))
                    .rounded(8.0)
                    .background(hex(0xf9e2af))
                    .child(label("MAX").font_size(11.0).bold().color(hex(0x11111b)))
            },
        ))
}

// 2. 中心数字读数: 文本内容变更标 LAYOUT | PAINT, 颜色随 accent 变化仅标 PAINT.
fn counter_readout(count: ReadSignal<usize>, accent: ReadSignal<Color>) -> impl View {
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
                .color(hex(0x7f849c)),
        )
}

// 3. 响应式进度条: 宽度与填充色由 ReadSignal 细粒度驱动.
fn progress_bar(count: ReadSignal<usize>, accent: ReadSignal<Color>) -> impl View {
    container()
        .size(360.0, 12.0)
        .rounded(6.0)
        .background(hex(0x181825))
        .border(1.0, hex(0x313244))
        .align(Alignment::CENTER_LEFT)
        .child(
            rect()
                .height(12.0)
                .width(move || (count.get() as f64 / MAX_STEPS as f64) * 360.0)
                .rounded(6.0)
                .background(accent),
        )
}

// 4. 动态 keyed 计数块 (ForEach): 增减计数仅挂载/销毁变更项.
fn tally_strip(count: ReadSignal<usize>) -> impl View {
    for_each(
        move || (0..count.get()).collect::<Vec<_>>(),
        |&idx| idx,
        move |idx| {
            let chip_color = match idx {
                11.. => hex(0xf9e2af),
                7..=10 => hex(0xa6e3a1),
                _ => hex(0x89b4fa),
            };
            rect().size(20.0, 42.0).rounded(7.0).background(chip_color)
        },
    )
    .horizontal()
    .gap(8.0)
    .align_center()
    .size(360.0, 66.0)
    .padding(12.0)
    .rounded(16.0)
    .background(hex(0x181825))
    .border(1.0, hex(0x313244))
}

// 5. 底部交互按钮行 (- 1 / Reset / + 1), 显式接收可写 Signal 并使用 count -= 1 / += 1.
fn controls(mut count: Signal<usize>) -> impl View {
    let text_fg = hex(0xcdd6f4);
    let dark_fg = hex(0x11111b);
    let primary = hex(0x89b4fa);

    row()
        .gap(12.0)
        .justify_center()
        .child(
            button(label("- 1").font_size(15.0).semibold().color(text_fg))
                .size(96.0, 48.0)
                .rounded(14.0)
                .border(1.0, hex(0x45475a))
                .colors(hex(0x313244), hex(0x45475a), hex(0x585b70))
                .aria_label("Decrement")
                .on_click(move || {
                    if count.get() > 0 {
                        count -= 1;
                    }
                }),
        )
        .child(
            button(label("Reset").font_size(14.0).medium().color(hex(0xf38ba8)))
                .size(96.0, 48.0)
                .rounded(14.0)
                .border(1.0, hex(0x45475a))
                .colors(hex(0x2a2b3c), hex(0x3c3244), hex(0x50384e))
                .aria_label("Reset")
                .on_click(move || {
                    count.set_if_changed(0);
                }),
        )
        .child(
            button(label("+ 1").font_size(15.0).bold().color(dark_fg))
                .size(144.0, 48.0)
                .rounded(14.0)
                .colors(primary, hex(0xa6c8ff), hex(0x74a0ec))
                .shadow(BoxShadow::drop(0.0, 8.0, 18.0, primary.with_alpha(0.3)))
                .aria_label("Increment")
                .on_click(move || {
                    if count.get() < MAX_STEPS {
                        count += 1;
                    }
                }),
        )
}
