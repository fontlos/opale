//! Reactive Todo list example demonstrating themed `TextInput`, `Button`, `Label`,
//! `ScrollView` long-list scrolling, zero-closure `ColorToken`/`Elevation` styling,
//! root `use_theme_controller().toggle()`, and real `.disabled(...)` interaction blocking.

use opale::prelude::*;
use opale::style::{use_theme, use_theme_controller};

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
            title: "Click Light/Dark to hot-swap Theme without losing state".to_owned(),
        },
        TodoItem {
            id: 3,
            title: "Scroll this list with mouse wheel or drag the scrollbar".to_owned(),
        },
        TodoItem {
            id: 4,
            title: "Add more tasks to see dynamic content clamping".to_owned(),
        },
        TodoItem {
            id: 5,
            title: "Verify clipped items outside the viewport ignore clicks".to_owned(),
        },
        TodoItem {
            id: 6,
            title: "Test Tab focus navigation across inputs and buttons".to_owned(),
        },
        TodoItem {
            id: 7,
            title: "Delete items to shrink scrollable height smoothly".to_owned(),
        },
        TodoItem {
            id: 8,
            title: "Enjoy zero-relayout cached fragment scrolling".to_owned(),
        },
    ]);
    let next_id = create_signal(9_u64);

    let card = column()
        .gap(18.0)
        .stretch()
        .width(500.0)
        .padding(28.0)
        .background(ColorToken::Surface)
        .rounded(24.0)
        .border(1.0, ColorToken::Border)
        .shadow(Elevation::Lg)
        .child(header(items.read_only()))
        .child(input_bar(draft, items, next_id))
        .child(todo_list(items));

    container().align_center().child(card)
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
    let theme = use_theme();
    let theme_ctrl = use_theme_controller();

    row()
        .min_height(30.0)
        .gap(10.0)
        .align_center()
        .child(
            container()
                .size(10.0, 10.0)
                .rounded(5.0)
                .background(ColorToken::Primary),
        )
        .child(
            label("OPALE TODO")
                .caption()
                .semibold()
                .letter_spacing(1.1)
                .muted(),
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
            .caption()
            .medium()
            .muted(),
        )
        .child(
            button(label(move || {
                if theme.with(|t| t.is_dark) {
                    "Light".to_owned()
                } else {
                    "Dark".to_owned()
                }
            }))
            .sm()
            .aria_label("Toggle dark or light theme")
            .on_click(move || theme_ctrl.toggle()),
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
                .lg()
                .placeholder("Add a new task...")
                .aria_label("New task")
                .on_submit(move |_| submit_draft(draft, items, next_id))
                .expanded(1.0),
        )
        .child(
            button(label("Add").bold())
                .primary()
                .lg()
                .width(76.0)
                .aria_label("Add task")
                .on_click(move || submit_draft(draft, items, next_id))
                .disabled(move || draft_read.with(|s| s.trim().is_empty())),
        )
}

fn todo_list(mut items: Signal<Vec<TodoItem>>) -> impl View {
    let items_read = items.read_only();

    show(
        move || items_read.is_empty(),
        || {
            container()
                .fill_width()
                .min_height(96.0)
                .rounded(16.0)
                .background(ColorToken::Backdrop)
                .border(1.0, ColorToken::Border)
                .align_center()
                .child(
                    label("No tasks yet. Type above and press Enter.")
                        .font_size(13.0)
                        .muted(),
                )
        },
    )
    .fallback(move || {
        scroll_view(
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
                        .background(ColorToken::Backdrop)
                        .border(1.0, ColorToken::Border)
                        .child(label(item.title).expanded(1.0))
                        .child(
                            button(label("Delete").color(ColorToken::Danger))
                                .sm()
                                .aria_label("Delete task")
                                .on_click(move || {
                                    items.retain(|t| t.id != id);
                                }),
                        )
                },
            )
            .gap(10.0)
            .stretch(),
        )
        .max_height(320.0)
        .aria_label("Todo items")
    })
}
