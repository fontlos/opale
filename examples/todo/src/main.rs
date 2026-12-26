//! Reactive Todo list example demonstrating themed `TextInput`, `Button`, `Label`,
//! live Dark/Light `theme_provider` hot-swapping, and real `.disabled(...)` interaction blocking.

use opale::prelude::*;
use opale::style::{BoxShadow, Theme, theme_provider, use_theme};

#[derive(Clone, Debug, PartialEq, Eq)]
struct TodoItem {
    id: u64,
    title: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    App::new()
        .with_window(
            WindowDescriptor::new()
                .with_title("Opale / todo")
                .with_size(880.0, 620.0),
        )
        .run(todo_app)
}

fn todo_app() -> impl View {
    let dark_mode = create_signal(true);
    let draft = create_signal(String::new());
    let items = create_signal(vec![
        TodoItem {
            id: 1,
            title: "Try typing with keyboard or IME".to_owned(),
        },
        TodoItem {
            id: 2,
            title: "Click Dark/Light to hot-swap Theme without losing state".to_owned(),
        },
    ]);
    let next_id = create_signal(3_u64);

    // 通过 theme_provider 演示零重建暗/亮色热切换 (仅触发 PAINT 补丁, 输入文本与列表状态完整保留).
    theme_provider(
        move || Theme::for_dark(dark_mode.get()),
        move || {
            let theme = use_theme();

            let card = column()
                .gap(18.0)
                .stretch()
                .width(500.0)
                .padding(28.0)
                .background(move || theme.with(|t| t.colors.surface))
                .rounded(24.0)
                .border(1.0, move || theme.with(|t| t.colors.border))
                .shadow(BoxShadow::drop(0.0, 22.0, 44.0, rgba(0, 0, 0, 0.35)))
                .child(header(theme, items.read_only(), dark_mode))
                .child(input_bar(draft, items, next_id))
                .child(todo_list(theme, items));

            container()
                .background(move || theme.with(|t| t.colors.backdrop))
                .align_center()
                .child(card)
        },
    )
}

fn submit_draft(
    mut draft: Signal<String>,
    mut items: Signal<Vec<TodoItem>>,
    mut next_id: Signal<u64>,
) {
    let title = draft.with(|s| s.trim().to_owned());
    if title.is_empty() {
        return;
    }
    let id = next_id.get();
    next_id += 1;
    items.push(TodoItem { id, title });
    draft.set(String::new());
}

fn header(
    theme: ReadSignal<Theme>,
    items: ReadSignal<Vec<TodoItem>>,
    mut dark_mode: Signal<bool>,
) -> impl View {
    let dark_read = dark_mode.read_only();

    row()
        .min_height(30.0)
        .gap(10.0)
        .align_center()
        .child(
            rect()
                .size(10.0, 10.0)
                .rounded(5.0)
                .background(move || theme.with(|t| t.colors.primary)),
        )
        .child(
            label("OPALE TODO")
                .font_size(12.0)
                .semibold()
                .letter_spacing(1.1)
                .color(move || theme.with(|t| t.colors.text_muted)),
        )
        .child(spacer())
        .child(
            label(move || {
                let n = items.len();
                if n == 1 {
                    "1 item".to_owned()
                } else {
                    format!("{n} items")
                }
            })
            .font_size(12.0)
            .medium()
            .color(move || theme.with(|t| t.colors.text_muted)),
        )
        .child(
            button(
                label(move || {
                    if dark_read.get() {
                        "Light".to_owned()
                    } else {
                        "Dark".to_owned()
                    }
                })
                .font_size(12.0)
                .medium(),
            )
            .height(28.0)
            .padding((10.0, 0.0))
            .rounded(8.0)
            .aria_label("Toggle dark or light theme")
            .on_click(move || dark_mode.update(|d| *d = !*d)),
        )
}

fn input_bar(
    draft: Signal<String>,
    items: Signal<Vec<TodoItem>>,
    next_id: Signal<u64>,
) -> impl View {
    let draft_read = draft.read_only();

    row()
        .gap(10.0)
        .align_center()
        .child(
            text_input(draft)
                .placeholder("Add a new task...")
                .font_size(14.0)
                .height(42.0)
                .rounded(12.0)
                .aria_label("New task")
                .on_submit(move |_| submit_draft(draft, items, next_id))
                .expanded(1.0),
        )
        .child(
            button(label("Add").font_size(14.0).bold())
                .primary()
                .size(76.0, 42.0)
                .rounded(12.0)
                .aria_label("Add task")
                .on_click(move || submit_draft(draft, items, next_id))
                .disabled(move || draft_read.with(|s| s.trim().is_empty())),
        )
}

fn todo_list(theme: ReadSignal<Theme>, mut items: Signal<Vec<TodoItem>>) -> impl View {
    let items_read = items.read_only();

    show(
        move || items_read.is_empty(),
        move || {
            container()
                .fill_width()
                .min_height(96.0)
                .rounded(16.0)
                .background(move || theme.with(|t| t.colors.backdrop))
                .border(1.0, move || theme.with(|t| t.colors.border))
                .align_center()
                .child(
                    label("No tasks yet. Type above and press Enter.")
                        .font_size(13.0)
                        .color(move || theme.with(|t| t.colors.text_muted)),
                )
        },
    )
    .fallback(move || {
        for_each(
            move || items_read.get(),
            |item| item.id,
            move |item| {
                let id = item.id;
                row()
                    .gap(12.0)
                    .align_center()
                    .min_height(44.0)
                    .padding((14.0, 8.0))
                    .rounded(12.0)
                    .background(move || theme.with(|t| t.colors.backdrop))
                    .border(1.0, move || theme.with(|t| t.colors.border))
                    .child(label(item.title).font_size(14.0).expanded(1.0))
                    .child(
                        button(
                            label("Delete")
                                .font_size(12.0)
                                .medium()
                                .color(move || theme.with(|t| t.colors.danger)),
                        )
                        .height(28.0)
                        .padding((10.0, 4.0))
                        .rounded(8.0)
                        .aria_label("Delete task")
                        .on_click(move || {
                            items.retain(|t| t.id != id);
                        }),
                    )
            },
        )
        .gap(10.0)
        .stretch()
    })
}
