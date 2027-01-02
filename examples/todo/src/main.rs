//! Reactive Todo list example demonstrating themed `TextInput`, `Button`, `Label`,
//! `Checkbox`, `Switch`, `ScrollView` long-list scrolling, zero-closure
//! `ColorToken`/`Elevation` styling, root `use_theme_controller().toggle()`,
//! and real `.disabled(...)` interaction blocking.

use opale::prelude::*;
use opale::style::{use_theme, use_theme_controller};

#[derive(Clone, Debug, PartialEq, Eq)]
struct TodoItem {
    id: u64,
    title: String,
    done: Signal<bool>,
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
    let hide_done = create_signal(false);
    let make_item = |id: u64, title: &str, done: bool| TodoItem {
        id,
        title: title.to_owned(),
        done: create_signal(done),
    };
    let items = create_signal(vec![
        make_item(1, "Try typing with keyboard or IME", false),
        make_item(
            2,
            "Click Light/Dark to hot-swap Theme without losing state",
            false,
        ),
        make_item(
            3,
            "Scroll this list with mouse wheel or drag the scrollbar",
            false,
        ),
        make_item(4, "Toggle checkboxes and test Hide done switch", true),
        make_item(
            5,
            "Verify clipped items outside the viewport ignore clicks",
            false,
        ),
        make_item(
            6,
            "Test Tab focus navigation across inputs and controls",
            false,
        ),
        make_item(
            7,
            "Delete items to shrink scrollable height smoothly",
            false,
        ),
        make_item(8, "Enjoy zero-relayout cached fragment scrolling", false),
    ]);
    let next_id = create_signal(9_u64);

    let card = column()
        .gap(18.0)
        .stretch()
        .width(520.0)
        .padding(28.0)
        .background(ColorToken::Surface)
        .rounded(24.0)
        .border(1.0, ColorToken::Border)
        .shadow(Elevation::Lg)
        .child(header(items.read_only(), hide_done))
        .child(input_bar(draft, items, next_id))
        .child(todo_list(items, hide_done.read_only()));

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
    let done = create_signal(false);
    items.push(TodoItem { id, title, done });
    draft.set(String::new());
}

fn header(items: ReadSignal<Vec<TodoItem>>, hide_done: Signal<bool>) -> impl View {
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
        .child(switch(hide_done).sm().label("Hide done"))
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

fn todo_list(mut items: Signal<Vec<TodoItem>>, hide_done: ReadSignal<bool>) -> impl View {
    let items_read = items.read_only();
    let visible_items = create_memo(move || {
        let filter_done = hide_done.get();
        items_read.with(|list| {
            list.iter()
                .filter(|item| !filter_done || !item.done.get())
                .cloned()
                .collect::<Vec<_>>()
        })
    });

    show(
        move || visible_items.with(Vec::is_empty),
        || {
            container()
                .fill_width()
                .min_height(96.0)
                .rounded(16.0)
                .background(ColorToken::Backdrop)
                .border(1.0, ColorToken::Border)
                .align_center()
                .child(
                    label("No visible tasks. Add one above or toggle Hide done.")
                        .font_size(13.0)
                        .muted(),
                )
        },
    )
    .fallback(move || {
        scroll_view(
            for_each(
                move || visible_items.get(),
                |item| item.id,
                move |item| {
                    let id = item.id;
                    let done = item.done;
                    let done_read = done.read_only();
                    row()
                        .gap(12.0)
                        .align_center()
                        .min_height(44.0)
                        .padding((14.0, 8.0))
                        .rounded(12.0)
                        .background(ColorToken::Backdrop)
                        .border(1.0, ColorToken::Border)
                        .child(checkbox(done).aria_label("Toggle task completed"))
                        .child(
                            label(item.title)
                                .color(move || {
                                    if done_read.get() {
                                        ColorToken::TextMuted
                                    } else {
                                        ColorToken::Text
                                    }
                                })
                                .expanded(1.0),
                        )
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
