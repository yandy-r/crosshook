//! The multi-line text field on a real display: a notes field with a max length and counter, a
//! field that takes Ctrl+Tab as a literal tab, a read-only one and a disabled one, between two
//! buttons, for walking Tab order, typing (including IME and the Steam on-screen keyboard) and
//! checking the theme.
//!
//! ```sh
//! cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets --example multiline_gallery
//! cargo run ... --example multiline_gallery -- --high-contrast --controller
//! ```
//!
//! Focus changes and edits are printed to stdout (`focus <id>`, `change <id> <chars> chars`).

mod gallery_common;

use crosshook_widgets::focus::{self, A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::form::FieldStatus;
use crosshook_widgets::multiline::{self, MultilineField, MultilineState};
use crosshook_widgets::theme::{ColorToken, Contrast, Theme, ThemeOptions};
use gpui::{
    div, px, size, AnyElement, App, AppContext as _, Bounds, Context, Entity, IntoElement,
    ParentElement as _, Render, Styled as _, Window, WindowBounds, WindowOptions,
};

const NOTES_MAX: usize = 120;

struct Gallery {
    focus: FocusLayer,
    printed: Option<FocusId>,
    notes: (Entity<MultilineState>, String),
    script: (Entity<MultilineState>, String),
    readonly: (Entity<MultilineState>, String),
    disabled: (Entity<MultilineState>, String),
}

impl Gallery {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = FocusLayer::new("multiline-gallery", cx);
        let mut state = |text: &str| (cx.new(|cx| MultilineState::new(window, cx)), text.into());
        Self {
            focus,
            printed: None,
            notes: state(""),
            script: state("# one command per line\nexport DXVK_HUD=fps"),
            readonly: state("Read-only text can be selected and copied,\nbut not edited."),
            disabled: state("Disabled: skipped by Tab."),
        }
    }

    fn button(&mut self, id: &'static str, window: &mut Window, cx: &mut App) -> AnyElement {
        Focusable::new(
            id,
            Zone::Content,
            A11y::new(Role::Button, id),
            div().px(px(12.)).py(px(8.)).child(id),
        )
        .on_activate(move |_, _| println!("activate {id}"))
        .build(&mut self.focus, window, cx)
    }
}

/// Routes a field's edits into one of the gallery's values, as a screen routes them into its
/// form.
fn on_change(
    cx: &mut Context<Gallery>,
    id: &'static str,
    slot: fn(&mut Gallery) -> &mut String,
) -> impl Fn(String, &mut Window, &mut App) + 'static {
    let me = cx.weak_entity();
    move |value, _, cx| {
        println!("change {id} {} chars", value.chars().count());
        me.update(cx, |g, cx| {
            *slot(g) = value;
            cx.notify();
        })
        .ok();
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        gallery_common::print_focus(&self.focus, &mut self.printed);
        let theme = cx.try_global::<Theme>().cloned().unwrap_or_default();

        let first = self.button("before", window, cx);
        let empty_notes = self.notes.1.trim().is_empty();
        let notes = MultilineField::new("notes", &self.notes.0, self.notes.1.clone())
            .label("Launch notes")
            .help("Shown on the launch page.")
            .placeholder("Anything to remember before launching")
            .required(true)
            .status(FieldStatus {
                error: empty_notes.then(|| "Notes are required.".into()),
                dirty: false,
            })
            .max_length(Some(NOTES_MAX))
            .on_change(on_change(cx, "notes", |g| &mut g.notes.1))
            .build(&mut self.focus, window, cx);
        let script = MultilineField::new("script", &self.script.0, self.script.1.clone())
            .label("Environment script")
            .help("Ctrl+Tab inserts a tab; Tab moves on.")
            .rows(6)
            .allow_tab(true)
            .on_change(on_change(cx, "script", |g| &mut g.script.1))
            .build(&mut self.focus, window, cx);
        let readonly = MultilineField::new("readonly", &self.readonly.0, self.readonly.1.clone())
            .label("Read-only")
            .rows(2)
            .readonly(true)
            .build(&mut self.focus, window, cx);
        let disabled = MultilineField::new("disabled", &self.disabled.0, self.disabled.1.clone())
            .label("Disabled")
            .rows(2)
            .disabled(true)
            .build(&mut self.focus, window, cx);
        let last = self.button("after", window, cx);

        let root = div()
            .size_full()
            .p(px(32.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .bg(theme.color(ColorToken::Bg))
            .text_color(theme.color(ColorToken::Text))
            .child(first)
            .child(notes)
            .child(script)
            .child(readonly)
            .child(disabled)
            .child(last);
        self.focus.install(root, |g: &mut Gallery| &mut g.focus, cx)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    let options = ThemeOptions {
        contrast: if flag("--high-contrast") {
            Contrast::High
        } else {
            Contrast::Standard
        },
        controller_mode: flag("--controller"),
        ..ThemeOptions::default()
    };
    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        // As `crosshook-ui` does: GPUI Kit's text fields follow its dark theme.
        gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
        Theme::set_global(Theme::new(options), cx);
        focus::bind_keys(cx);
        multiline::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(900.), px(900.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some("crosshook-multiline-gallery".into()),
                ..WindowOptions::default()
            },
            |window, cx| cx.new(|cx| Gallery::new(window, cx)),
        )
        .expect("open the gallery window");
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
