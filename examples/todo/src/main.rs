//! Minimal reactive Todo list example demonstrating `TextInput`, `Label`, `ForEach`,
//! `min_height`, and `.opacity(...)`.

use opale::color::hex;
use opale::prelude::*;
use opale::style::BoxShadow;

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
    let draft = create_signal(String::new());
    let items = create_signal(vec![
        TodoItem {
            id: 1,
            title: "Try typing with keyboard or IME".to_owned(),
        },
        TodoItem {
            id: 2,
            title: "Press Enter or click Add to append a task".to_owned(),
        },
    ]);
    let next_id = create_signal(3_u64);

    let backdrop = hex(0x181825);
    let card_bg = hex(0x1e1e2e);
    let card_border = hex(0x313244);

    let card = column()
        .gap(18.0)
        .stretch()
        .width(480.0)
        .padding(28.0)
        .background(card_bg)
        .rounded(24.0)
        .border(1.0, card_border)
        .shadow(BoxShadow::drop(0.0, 22.0, 44.0, rgba(0, 0, 0, 0.57)))
        .child(header(items.read_only()))
        .child(input_bar(draft, items, next_id))
        .child(todo_list(items));

    container().background(backdrop).align_center().child(card)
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

fn header(items: ReadSignal<Vec<TodoItem>>) -> impl View {
    row()
        .min_height(24.0)
        .gap(10.0)
        .align_center()
        .child(
            rect()
                .size(10.0, 10.0)
                .rounded(5.0)
                .background(hex(0x89b4fa)),
        )
        .child(
            label("OPALE TODO")
                .font_size(12.0)
                .semibold()
                .letter_spacing(1.1)
                .color(hex(0xa6adc8)),
        )
        .child(spacer())
        .child(
            label(move || {
                let n = items.with(Vec::len);
                if n == 1 {
                    "1 item".to_owned()
                } else {
                    format!("{n} items")
                }
            })
            .font_size(12.0)
            .medium()
            .color(hex(0x7f849c)),
        )
}

fn input_bar(
    draft: Signal<String>,
    items: Signal<Vec<TodoItem>>,
    next_id: Signal<u64>,
) -> impl View {
    let primary = hex(0x89b4fa);
    let dark_fg = hex(0x11111b);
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
            button(label("Add").font_size(14.0).bold().color(dark_fg))
                .size(76.0, 42.0)
                .rounded(12.0)
                .colors(primary, hex(0xa6c8ff), hex(0x74a0ec))
                .aria_label("Add task")
                .on_click(move || submit_draft(draft, items, next_id))
                .opacity(move || {
                    if draft_read.with(|s| s.trim().is_empty()) {
                        0.45
                    } else {
                        1.0
                    }
                }),
        )
}

fn todo_list(mut items: Signal<Vec<TodoItem>>) -> impl View {
    let items_read = items.read_only();

    show(
        move || items_read.with(Vec::is_empty),
        move || {
            container()
                .fill_width()
                .min_height(96.0)
                .rounded(16.0)
                .background(hex(0x181825))
                .border(1.0, hex(0x313244))
                .align_center()
                .child(
                    label("No tasks yet. Type above and press Enter.")
                        .font_size(13.0)
                        .color(hex(0x6c7086)),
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
                    .background(hex(0x181825))
                    .border(1.0, hex(0x313244))
                    .child(
                        label(item.title)
                            .font_size(14.0)
                            .color(hex(0xcdd6f4))
                            .expanded(1.0),
                    )
                    .child(
                        button(
                            label("Delete")
                                .font_size(12.0)
                                .medium()
                                .color(hex(0xf38ba8)),
                        )
                        .height(28.0)
                        .padding((10.0, 4.0))
                        .rounded(8.0)
                        .border(1.0, hex(0x45475a))
                        .colors(hex(0x2a2b3c), hex(0x3c3244), hex(0x50384e))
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
