//! Real GPUI Kit widgets (`Input`, `Select`) in the crosshook focus layer, for walking them on a
//! real display with the keyboard.
//!
//! ```sh
//! cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-ui --example focus_kit
//! ```
//!
//! Every focus change, button activation and confirmed Select value is printed to stdout
//! (`focus <id>`, `activate <id>`, `select proton <value>`), the Select's menu opening and
//! closing (`menu proton open|closed`), and each input's text whenever it
//! changes (`text <id> "<value>"`), so a walkthrough can be checked against a log as well as by
//! eye. The `focus_kit` tests drive the same form headless.

mod form;

use form::Form;
use gpui::{px, size, App, AppContext as _, Bounds, Entity, WindowBounds, WindowOptions};
use gpui_kit::component::input::{InputEvent, InputState};

/// Prints each focus change between frames.
fn print_focus(form: &Entity<Form>, cx: &mut App) {
    let mut printed = None;
    cx.observe(form, move |form, cx| {
        let focused = form.read(cx).focus.zones().focused().cloned();
        if focused != printed {
            if let Some(id) = &focused {
                println!("focus {id}");
            }
            printed = focused;
        }
    })
    .detach();
}

/// Prints `menu proton open` / `menu proton closed` when the Select's menu opens or closes.
fn print_menu(form: &Entity<Form>, cx: &mut App) {
    let proton = form.read(cx).proton.clone();
    let form = form.downgrade();
    let mut was_open = false;
    cx.observe(&proton, move |_, cx| {
        let Some(open) = form.upgrade().map(|form| form.read(cx).proton_is_open(cx)) else {
            return;
        };
        if open != was_open {
            println!("menu proton {}", if open { "open" } else { "closed" });
            was_open = open;
        }
    })
    .detach();
}

fn print_text(id: &'static str, input: &Entity<InputState>, cx: &mut App) {
    cx.subscribe(input, move |input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            println!("text {id} {:?}", input.read(cx).value());
        }
    })
    .detach();
}

fn main() {
    gpui_kit::application().run(|cx: &mut App| {
        gpui_kit::init(cx);
        crosshook_ui::platform::kit_focus::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1100.), px(400.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("crosshook-focus-kit".into()),
            ..WindowOptions::default()
        };
        let (_, form) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Form::new(true, window, cx))
        })
        .expect("open the focus_kit window");
        print_focus(&form, cx);
        print_menu(&form, cx);
        let (search, notes) = {
            let form = form.read(cx);
            (form.search.clone(), form.notes.clone())
        };
        print_text("search", &search, cx);
        print_text("notes", &notes, cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
