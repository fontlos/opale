//! Interactive controls gallery showcasing Opale

use opale::geometry::RoundedRectRadii;
use opale::prelude::*;
use opale::style::{use_theme, use_theme_controller};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    App::new()
        .with_window(
            WindowDescriptor::new()
                .with_title("Opale / gallery")
                .with_size(760.0, 680.0),
        )
        .run(gallery_app)
}

fn gallery_app() -> impl View {
    let theme = use_theme();
    let theme_ctrl = use_theme_controller();

    let disable_controls = create_signal(false);
    let agree = create_signal(true);
    let notifications = create_signal(true);
    let volume = create_signal(65.0_f64);
    let username = create_signal("opale_dev".to_owned());
    let notes = create_signal(
        "Multi-line TextArea:\n- Try dragging to select across lines\n- Press Enter to add lines\n- Scroll with mouse wheel or overlay scrollbar"
            .to_owned(),
    );
    let active_tag = create_signal("ScrollView".to_owned());

    let disable_read = disable_controls.read_only();
    let volume_read = volume.read_only();
    let notes_read = notes.read_only();
    let tag_read = active_tag.read_only();

    let hero = container()
        .fill_width()
        .padding((24.0, 20.0))
        .rounded_radii(RoundedRectRadii::new(20.0, 20.0, 6.0, 6.0))
        .gradient(LinearGradient::horizontal(
            ColorToken::Primary,
            ColorToken::Success,
        ))
        .child(
            row()
                .align_center()
                .gap(12.0)
                .child(
                    column()
                        .gap(4.0)
                        .child(
                            label("OPALE CONTROLS GALLERY")
                                .heading()
                                .color(ColorToken::OnPrimary),
                        )
                        .child(
                            label("Pure-Rust fine-grained reactive UI with zero-effect theming")
                                .caption()
                                .color(ColorToken::OnPrimary.alpha(0.85)),
                        )
                        .expanded(1.0),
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
                    .on_click(move || theme_ctrl.toggle()),
                ),
        );

    let toolbar = row()
        .gap(16.0)
        .align_center()
        .padding((18.0, 12.0))
        .rounded_radii(RoundedRectRadii::new(6.0, 6.0, 16.0, 16.0))
        .background(ColorToken::Surface)
        .border(1.0, ColorToken::Border)
        .child(
            switch(disable_controls)
                .sm()
                .label("Disable controls below"),
        )
        .child(spacer())
        .child(
            label(move || format!("Selected tag: {}", tag_read.get()))
                .caption()
                .muted(),
        );

    let form_card = section_card(
        "Form Controls",
        column()
            .gap(14.0)
            .stretch()
            .child(
                row()
                    .gap(20.0)
                    .align_center()
                    .child(checkbox(agree).label("Enable notifications"))
                    .child(switch(notifications).label("Auto-sync theme")),
            )
            .child(
                row()
                    .gap(12.0)
                    .align_center()
                    .child(label("Volume").body_strong().width_label())
                    .child(
                        slider(volume, 0.0..=100.0)
                            .step(5.0)
                            .fill_width()
                            .expanded(1.0),
                    )
                    .child(
                        label(move || format!("{}%", volume_read.get().round() as i64))
                            .caption()
                            .monospace()
                            .muted(),
                    ),
            )
            .child(
                row()
                    .gap(10.0)
                    .align_center()
                    .child(button(label("Primary").bold()).primary())
                    .child(button(label("Secondary")))
                    .child(button(label("Danger")).danger())
                    .child(button(label("Ghost")).ghost()),
            ),
    )
    .disabled(disable_read);

    let text_card = section_card(
        "Text Input & Multi-line TextArea",
        column()
            .gap(12.0)
            .stretch()
            .child(
                text_input(username)
                    .placeholder("Username...")
                    .aria_label("Username")
                    .width(320.0),
            )
            .child(
                text_area(notes)
                    .rows(4)
                    .placeholder("Write multi-line notes...")
                    .aria_label("Notes")
                    .width(560.0),
            )
            .child(
                label(move || {
                    notes_read.with(|s| {
                        let lines = s.lines().count().max(1);
                        let chars = s.chars().count();
                        format!("{lines} lines, {chars} chars")
                    })
                })
                .caption()
                .muted(),
            ),
    )
    .disabled(disable_read);

    let tags = [
        "ScrollView",
        "Checkbox",
        "Switch",
        "Slider",
        "TextInput",
        "TextArea",
        "Wrap",
        "LinearGradient",
        "RoundedRectRadii",
        "Zero-Effect Theme",
    ];
    let tag_chips: Vec<AnyView> = tags
        .into_iter()
        .map(|name| {
            let mut active = active_tag;
            button(label(name))
                .sm()
                .on_click(move || active.set(name.to_owned()))
                .into_any()
        })
        .collect();

    let wrap_card = section_card(
        "Flow-Wrapping Chips (Wrap)",
        wrap().spacing(8.0).children(tag_chips),
    )
    .disabled(disable_read);

    let body = column()
        .gap(16.0)
        .stretch()
        .padding(24.0)
        .child(hero)
        .child(toolbar)
        .child(form_card)
        .child(text_card)
        .child(wrap_card);

    scroll_view(body)
        .fill()
        .aria_label("Gallery scroll viewport")
}

fn section_card(title: &'static str, content: impl View) -> impl View {
    column()
        .gap(12.0)
        .stretch()
        .padding(18.0)
        .rounded(16.0)
        .background(ColorToken::Surface)
        .border(1.0, ColorToken::Border)
        .shadow(Elevation::Sm)
        .child(label(title).subtitle())
        .child(content)
}

trait LabelWidthExt: View + Sized {
    fn width_label(self) -> impl View {
        container().width(64.0).child(self)
    }
}

impl<V: View + Sized> LabelWidthExt for V {}
