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
        .run_view(counter_app)
}

fn counter_app(scope: ScopeId) -> impl View {
    let count = scope.signal(4_usize);

    // 随计数平滑切换主题色: 蓝色 (常规) -> 翡翠绿 (高值) -> 琥珀金 (满格).
    let accent = scope.memo(move || match count.get() {
        0 => Color::from_rgb8(88, 91, 112),
        1..=7 => Color::from_rgb8(137, 180, 250),
        8..=11 => Color::from_rgb8(166, 227, 161),
        _ => Color::from_rgb8(249, 226, 175),
    });

    let backdrop = Color::from_rgb8(24, 24, 37);
    let card_bg = Color::from_rgb8(30, 30, 46);
    let card_border = Color::from_rgb8(49, 50, 68);
    let track_bg = Color::from_rgb8(24, 24, 37);
    let icon_fg = Color::from_rgb8(205, 214, 244);
    let dark_fg = Color::from_rgb8(17, 17, 27);

    // 1. 顶部状态条: 动态指示灯 + 满格高亮徽标 (使用 Show).
    let status_bar = row((
        box_view()
            .size(12.0, 12.0)
            .corner_radius(6.0)
            .background_reactive(move || accent.get()),
        box_view()
            .size(96.0, 10.0)
            .corner_radius(5.0)
            .background(Color::from_rgb8(69, 71, 90)),
        expanded(1.0, box_view().size(1.0, 1.0)),
        show(
            move || count.get() == MAX_STEPS,
            move || {
                box_view()
                    .size(56.0, 16.0)
                    .corner_radius(8.0)
                    .background(Color::from_rgb8(249, 226, 175))
            },
        ),
    ))
    .gap(10.0)
    .cross_axis_alignment(CrossAxisAlignment::Center);

    // 2. 响应式进度条: 宽度与填充色由 Signal/Memo 细粒度驱动.
    let progress_bar = container(
        box_view()
            .height(14.0)
            .width_reactive(move || (count.get() as f64 / MAX_STEPS as f64) * 360.0)
            .corner_radius(7.0)
            .background_reactive(move || accent.get()),
    )
    .size(360.0, 14.0)
    .corner_radius(7.0)
    .background(track_bg)
    .border(1.0, card_border)
    .align(Alignment::CENTER_LEFT);

    // 3. 动态 keyed 计数块 (ForEach): 增减计数仅挂载/销毁变更项.
    let tally_strip = container(
        for_each(
            move || (0..count.get()).collect::<Vec<_>>(),
            |&idx| idx,
            move |idx| {
                let chip_color = if idx >= 11 {
                    Color::from_rgb8(249, 226, 175)
                } else if idx >= 7 {
                    Color::from_rgb8(166, 227, 161)
                } else {
                    Color::from_rgb8(137, 180, 250)
                };
                box_view()
                    .size(20.0, 44.0)
                    .corner_radius(7.0)
                    .background(chip_color)
            },
        )
        .horizontal()
        .gap(8.0)
        .cross_axis_alignment(CrossAxisAlignment::Center),
    )
    .size(360.0, 68.0)
    .padding(12.0)
    .corner_radius(16.0)
    .background(track_bg)
    .border(1.0, card_border)
    .align(Alignment::CENTER_LEFT);

    // 4. 底部交互按钮行 (- / Reset / +), 悬停与按压仅标 PAINT 脏位.
    let minus_icon = box_view()
        .size(18.0, 3.5)
        .corner_radius(2.0)
        .background(icon_fg);

    let reset_icon = box_view()
        .size(14.0, 14.0)
        .corner_radius(4.0)
        .background(Color::from_rgb8(243, 139, 168));

    let plus_icon = stack((
        box_view()
            .size(18.0, 3.5)
            .corner_radius(2.0)
            .background(dark_fg),
        box_view()
            .size(3.5, 18.0)
            .corner_radius(2.0)
            .background(dark_fg),
    ))
    .alignment(Alignment::CENTER);

    let controls = row((
        button(scope, minus_icon, move || {
            count.update(|n| *n = n.saturating_sub(1));
        })
        .size(96.0, 52.0)
        .corner_radius(14.0)
        .border(1.0, Color::from_rgb8(69, 71, 90))
        .colors(
            Color::from_rgb8(49, 50, 68),
            Color::from_rgb8(69, 71, 90),
            Color::from_rgb8(88, 91, 112),
        )
        .label("Decrement"),
        button(scope, reset_icon, move || {
            count.set_if_changed(0);
        })
        .size(96.0, 52.0)
        .corner_radius(14.0)
        .border(1.0, Color::from_rgb8(69, 71, 90))
        .colors(
            Color::from_rgb8(42, 43, 60),
            Color::from_rgb8(60, 50, 68),
            Color::from_rgb8(80, 56, 78),
        )
        .label("Reset"),
        button(scope, plus_icon, move || {
            count.update(|n| *n = (*n + 1).min(MAX_STEPS));
        })
        .size(144.0, 52.0)
        .corner_radius(14.0)
        .colors(
            Color::from_rgb8(137, 180, 250),
            Color::from_rgb8(166, 200, 255),
            Color::from_rgb8(116, 160, 236),
        )
        .shadow(BoxShadow::new(
            Vec2::new(0.0, 8.0),
            18.0,
            Color::from_rgba8(137, 180, 250, 75),
        ))
        .label("Increment"),
    ))
    .gap(12.0)
    .main_axis_alignment(MainAxisAlignment::Center);

    let card = container(
        column((status_bar, tally_strip, progress_bar, controls))
            .gap(20.0)
            .cross_axis_alignment(CrossAxisAlignment::Stretch),
    )
    .width(420.0)
    .padding(30.0)
    .background(card_bg)
    .corner_radius(24.0)
    .border(1.0, card_border)
    .shadow(BoxShadow::new(
        Vec2::new(0.0, 22.0),
        44.0,
        Color::from_rgba8(0, 0, 0, 145),
    ));

    container(card)
        .background(backdrop)
        .align(Alignment::CENTER)
}
