//! Interactive fine-grained reactive counter and stepped meter example.

use opale::prelude::*;

const MAX_STEPS: usize = 12;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    App::new()
        .with_window(
            WindowDescriptor::new()
                .with_title("Opale / counter")
                .with_size(880.0, 560.0),
        )
        .run(counter_app)
}

fn counter_app() -> impl View {
    let mut count = signal(4_usize);

    // 随计数平滑切换主题色: 蓝色 (常规) -> 翡翠绿 (高值) -> 琥珀金 (满格).
    let accent = memo(move || match count.get() {
        0 => hex(0x585b70),
        1..=7 => hex(0x89b4fa),
        8..=11 => hex(0xa6e3a1),
        _ => hex(0xf9e2af),
    });

    let backdrop = hex(0x181825);
    let card_bg = hex(0x1e1e2e);
    let card_border = hex(0x313244);
    let track_bg = hex(0x181825);
    let icon_fg = hex(0xcdd6f4);
    let dark_fg = hex(0x11111b);

    // 1. 顶部状态条: 动态指示灯 + 满格高亮徽标 (使用 Show).
    let status_bar = row()
        .gap(10.0)
        .align_center()
        .child(rect().size(12.0, 12.0).rounded(6.0).background(accent))
        .child(
            rect()
                .size(96.0, 10.0)
                .rounded(5.0)
                .background(hex(0x45475a)),
        )
        .child(spacer())
        .child(show(
            move || count.get() == MAX_STEPS,
            move || {
                rect()
                    .size(56.0, 16.0)
                    .rounded(8.0)
                    .background(hex(0xf9e2af))
            },
        ));

    // 2. 响应式进度条: 宽度与填充色由 Signal/Memo 细粒度驱动.
    let progress_bar = container()
        .size(360.0, 14.0)
        .rounded(7.0)
        .background(track_bg)
        .border(1.0, card_border)
        .align(Alignment::CENTER_LEFT)
        .child(
            rect()
                .height(14.0)
                .width(move || (count.get() as f64 / MAX_STEPS as f64) * 360.0)
                .rounded(7.0)
                .background(accent),
        );

    // 3. 动态 keyed 计数块 (ForEach): 增减计数仅挂载/销毁变更项.
    let tally_strip = for_each(
        move || (0..count.get()).collect::<Vec<_>>(),
        |&idx| idx,
        move |idx| {
            let chip_color = match idx {
                11.. => hex(0xf9e2af),
                7..=10 => hex(0xa6e3a1),
                _ => hex(0x89b4fa),
            };
            rect().size(20.0, 44.0).rounded(7.0).background(chip_color)
        },
    )
    .horizontal()
    .gap(8.0)
    .align_center()
    .size(360.0, 68.0)
    .padding(12.0)
    .rounded(16.0)
    .background(track_bg)
    .border(1.0, card_border);

    // 4. 底部交互按钮行 (- / Reset / +), 悬停与按压仅标 PAINT 脏位.
    let minus_icon = rect().size(18.0, 3.5).rounded(2.0).background(icon_fg);
    let reset_icon = rect()
        .size(14.0, 14.0)
        .rounded(4.0)
        .background(hex(0xf38ba8));
    let plus_icon = stack()
        .align_center()
        .child(rect().size(18.0, 3.5).rounded(2.0).background(dark_fg))
        .child(rect().size(3.5, 18.0).rounded(2.0).background(dark_fg));

    let primary = hex(0x89b4fa);
    let controls = row()
        .gap(12.0)
        .justify_center()
        .child(
            button(minus_icon)
                .size(96.0, 52.0)
                .rounded(14.0)
                .border(1.0, hex(0x45475a))
                .colors(hex(0x313244), hex(0x45475a), hex(0x585b70))
                .label("Decrement")
                .on_click(move || count.update(|n| *n = n.saturating_sub(1))),
        )
        .child(
            button(reset_icon)
                .size(96.0, 52.0)
                .rounded(14.0)
                .border(1.0, hex(0x45475a))
                .colors(hex(0x2a2b3c), hex(0x3c3244), hex(0x50384e))
                .label("Reset")
                .on_click(move || {
                    count.set_if_changed(0);
                }),
        )
        .child(
            button(plus_icon)
                .size(144.0, 52.0)
                .rounded(14.0)
                .colors(primary, hex(0xa6c8ff), hex(0x74a0ec))
                .shadow(BoxShadow::drop(0.0, 8.0, 18.0, primary.with_alpha(0.3)))
                .label("Increment")
                .on_click(move || count.update(|n| *n = (*n + 1).min(MAX_STEPS))),
        );

    let card = column()
        .gap(20.0)
        .stretch()
        .width(420.0)
        .padding(30.0)
        .background(card_bg)
        .rounded(24.0)
        .border(1.0, card_border)
        .shadow(BoxShadow::drop(0.0, 22.0, 44.0, rgba(0, 0, 0, 0.57)))
        .children((status_bar, tally_strip, progress_bar, controls));

    container().background(backdrop).align_center().child(card)
}
