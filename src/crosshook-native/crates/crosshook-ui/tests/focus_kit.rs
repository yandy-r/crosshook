//! Real GPUI Kit widgets (`Input`, `Select`) wrapped with `Focusable::handle` in the crosshook
//! focus layer, driven by real keystrokes through the real keymaps (GPUI Kit's, then the layer's
//! from `platform::kit_focus::bind_keys`). The `focus_kit` example walks the same form on a real
//! display.

#[path = "../examples/focus_kit/form.rs"]
mod form;

use form::Form;
use gpui::{
    px, size, AppContext as _, Bounds, Entity, TestAppContext, WindowBounds, WindowHandle,
    WindowOptions,
};
use gpui_kit::component::input::InputState;

struct Opened {
    window: WindowHandle<gpui_kit::base::Root>,
    form: Entity<Form>,
}

impl Opened {
    /// Opens the form the way the app would, with nothing focused.
    fn new(cx: &mut TestAppContext) -> Self {
        let mut built = None;
        let window = cx.update(|cx| {
            gpui_kit::init(cx);
            crosshook_ui::platform::kit_focus::bind_keys(cx);
            let bounds = Bounds {
                origin: gpui::Point::default(),
                size: size(px(1280.), px(800.)),
            };
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| {
                    let form = cx.new(|cx| Form::new(false, window, cx));
                    built = Some(form.clone());
                    cx.new(|cx| gpui_kit::base::Root::new(form, window, cx))
                },
            )
            .expect("open window")
        });
        cx.run_until_parked();
        let form = built.expect("the window built the form");
        Self { window, form }
    }

    /// Opens the form and Tab-focuses `id`.
    fn focused_on(cx: &mut TestAppContext, id: &str) -> Self {
        let f = Self::new(cx);
        for _ in 0..6 {
            f.keys(cx, "tab");
            if f.focused(cx).as_deref() == Some(id) {
                return f;
            }
        }
        panic!("Tab never reached {id}");
    }

    fn keys(&self, cx: &mut TestAppContext, keys: &str) {
        cx.simulate_keystrokes(self.window.into(), keys);
        cx.run_until_parked();
    }

    /// The control the focus layer has focused.
    fn focused(&self, cx: &mut TestAppContext) -> Option<String> {
        self.form
            .read_with(cx, |form, _| form.focus.zones().focused().cloned())
            .map(|id| id.as_str().to_owned())
    }

    fn text(&self, cx: &mut TestAppContext, input: fn(&Form) -> &Entity<InputState>) -> String {
        self.form
            .read_with(cx, |form, cx| input(form).read(cx).value().to_string())
    }

    fn menu_open(&self, cx: &mut TestAppContext) -> bool {
        self.form.read_with(cx, Form::proton_is_open)
    }

    fn proton(&self, cx: &mut TestAppContext) -> Option<&'static str> {
        self.form.read_with(cx, |form, cx| {
            form.proton.read(cx).selected_value().copied()
        })
    }

    fn log(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.form.read_with(cx, |form, _| form.log.borrow().clone())
    }
}

#[gpui::test]
fn typing_a_space_into_a_focused_input_inserts_it(cx: &mut TestAppContext) {
    let f = Opened::focused_on(cx, "search");
    f.keys(cx, "h i space t h e r e space");
    assert_eq!(f.text(cx, |f| &f.search), "hi there ");
    f.keys(cx, "enter");
    assert_eq!(f.focused(cx).as_deref(), Some("search"));
    assert!(f.log(cx).is_empty(), "Space and Enter activated nothing");

    // Tab still leaves a single-line input, and the next input takes spaces too.
    f.keys(cx, "tab tab tab a space b");
    assert_eq!(f.focused(cx).as_deref(), Some("notes"));
    assert_eq!(f.text(cx, |f| &f.notes), "a b");
    assert_eq!(
        f.text(cx, |f| &f.search),
        "hi there ",
        "search kept its text"
    );
}

#[gpui::test]
fn enter_and_space_open_a_select_and_the_keyboard_picks_an_item(cx: &mut TestAppContext) {
    let f = Opened::focused_on(cx, "proton");
    assert!(!f.menu_open(cx));

    f.keys(cx, "enter");
    assert!(f.menu_open(cx), "Enter opens the Select");
    f.keys(cx, "down enter");
    assert!(!f.menu_open(cx));
    assert_eq!(
        f.proton(cx),
        Some("Proton 10.0"),
        "Down moved within the menu"
    );
    assert_eq!(f.log(cx), ["select proton Proton 10.0"]);
    assert_eq!(f.focused(cx).as_deref(), Some("proton"));

    f.keys(cx, "space");
    assert!(f.menu_open(cx), "Space opens the Select");
    f.keys(cx, "down escape");
    assert!(!f.menu_open(cx));
    assert_eq!(f.proton(cx), Some("Proton 10.0"), "Escape keeps the value");
    assert_eq!(f.focused(cx).as_deref(), Some("proton"));

    // Focus is back on the trigger, so the next Tab moves on.
    f.keys(cx, "tab");
    assert_eq!(f.focused(cx).as_deref(), Some("launch"));
}

#[gpui::test]
fn up_and_down_pass_a_closed_select_without_opening_it(cx: &mut TestAppContext) {
    let f = Opened::focused_on(cx, "proton");
    f.keys(cx, "down");
    assert_eq!(f.focused(cx).as_deref(), Some("save"));
    assert!(
        !f.menu_open(cx),
        "Down did not open the menu behind the next control"
    );

    f.keys(cx, "up");
    assert_eq!(f.focused(cx).as_deref(), Some("proton"));
    assert!(!f.menu_open(cx), "Up did not open it either");
    assert_eq!(f.proton(cx), Some(form::PROTONS[0]));

    f.keys(cx, "left right right");
    assert_eq!(
        f.focused(cx).as_deref(),
        Some("launch"),
        "Left and Right cross the Select too"
    );
}

#[gpui::test]
fn an_input_keeps_left_and_right_but_passes_up_and_down(cx: &mut TestAppContext) {
    let f = Opened::focused_on(cx, "search");
    f.keys(cx, "a b left left x");
    assert_eq!(f.focused(cx).as_deref(), Some("search"));
    assert_eq!(f.text(cx, |f| &f.search), "xab", "Left moved the caret");
    f.keys(cx, "down");
    assert_eq!(f.focused(cx).as_deref(), Some("notes"));
    f.keys(cx, "up");
    assert_eq!(f.focused(cx).as_deref(), Some("search"));
}
