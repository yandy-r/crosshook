//! The shared shell and helpers of the overlay suites.
//!
//! [`Shell`] is a root view wired the way the docs of [`crate::overlay`] describe: a
//! [`FocusLayer`] and an [`Overlays`], a small base UI of four focusables (`base.open`,
//! `base.other`, `base.card` inside a context-menu trigger, `base.tip` inside a tooltip wrapper),
//! and an outer key context whose handler counts the Escapes that propagated past the overlay root.
//!
//! Time comes only from the executor clock: [`advance`] moves it and parks, and nothing here reads
//! `Instant::now()`. Positions come from the registered focusable rects ([`rect_of`]), because
//! `debug_bounds` is `None` outside debug test builds.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    div, px, size, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, Window,
    WindowBounds, WindowHandle, WindowOptions,
};

use crate::focus::{
    bind_keys as bind_focus_keys, A11y, FocusId, FocusLayer, Focusable, Rect, Role, Zone,
};
use crate::overlay::keys::{bind_keys as bind_overlay_keys, DismissOverlay};
use crate::overlay::{
    context_menu, Announcer, ConfirmSpec, MenuItem, Overlays, Politeness, Tooltip,
};
use crate::theme::{Theme, ThemeOptions};

/// The announcements a [`RecordingAnnouncer`] heard, in order.
pub(crate) type Announced = Rc<RefCell<Vec<(String, Politeness)>>>;

/// An [`Announcer`] that records what it is asked to say.
#[derive(Clone, Default)]
pub(crate) struct RecordingAnnouncer(pub(crate) Announced);

impl Announcer for RecordingAnnouncer {
    fn announce(&self, message: &str, politeness: Politeness, _cx: &mut gpui::App) {
        self.0.borrow_mut().push((message.to_owned(), politeness));
    }
}

/// How a test opens the shell.
#[derive(Clone, Copy, Default)]
pub(crate) struct HarnessOpts {
    /// The options of the `Theme` global (controller mode, reduced motion, ...).
    pub(crate) theme: ThemeOptions,
    /// Tab once after opening, so `base.open` holds focus the way a keyboard user lands on it.
    pub(crate) focus_first: bool,
    pub(crate) overlays_first: bool,
    pub(crate) nested_menus: bool,
    pub(crate) window_size: Option<(f32, f32)>,
}

/// The items of the `base.card` menu until a test replaces them: two enabled actions around a
/// disabled one, then a third.
pub(crate) fn default_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::action("first", "First"),
        MenuItem::action("off", "Disabled").disabled(),
        MenuItem::action("second", "Second"),
        MenuItem::action("third", "Third"),
    ]
}

/// The root view of every overlay suite. Fields are public to the suites so they can read what
/// the shell recorded.
pub(crate) struct Shell {
    pub(crate) focus: FocusLayer,
    overlays_first: bool,
    nested_menus: bool,
    tooltip: Tooltip,
    pub(crate) tooltip_offset: f32,
    pub(crate) overlays: Overlays,
    /// Frames drawn so far; a stable count over a long [`advance`] proves nothing redraws idle.
    pub(crate) renders: Rc<Cell<u32>>,
    /// Escapes that reached a handler outside the overlay root (that propagated).
    pub(crate) escaped: Rc<Cell<u32>>,
    /// The items the `base.card` menu opens with; replace the contents to change the menu.
    pub(crate) menu_items: Rc<RefCell<Vec<MenuItem>>>,
    /// The ids chosen in the `base.card` menu, in order.
    pub(crate) selected: Rc<RefCell<Vec<String>>>,
    /// What toasts and alerts announced.
    pub(crate) announced: Announced,
}

fn button(id: &'static str, label: &'static str) -> Focusable {
    Focusable::new(
        id,
        Zone::Content,
        A11y::new(Role::Button, label),
        div().w(px(100.)).h(px(40.)).child(label),
    )
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        self.focus.begin_frame(window, cx);
        let focus = &mut self.focus;
        let open = button("base.open", "Open").build(focus, window, cx);
        let other = button("base.other", "Other").build(focus, window, cx);
        let card = button("base.card", "Card").build(focus, window, cx);

        let items = self.menu_items.clone();
        let selected = self.selected.clone();
        let card = context_menu(
            &self.overlays,
            "base.card.menu",
            card,
            move |_, _| items.borrow().clone(),
            move |id, _, _| selected.borrow_mut().push(id.to_owned()),
        );
        let card = if self.nested_menus {
            let selected = self.selected.clone();
            context_menu(
                &self.overlays,
                "base.card.outer-menu",
                card,
                |_, _| vec![MenuItem::action("outer", "Outer")],
                move |id, _, _| selected.borrow_mut().push(id.to_owned()),
            )
        } else {
            card
        };
        let tip = self.tooltip.wrap_focusable(
            &self.overlays,
            button("base.tip", "Tip"),
            focus,
            window,
            cx,
        );

        let mut root = div().size_full().child(
            div()
                .flex()
                .gap(px(20.))
                .p(px(20.))
                .child(open)
                .child(other)
                .child(card)
                .child(div().mt(px(self.tooltip_offset)).child(tip)),
        );
        if let Some(layers) = self.overlays.render(&mut self.focus, window, cx) {
            root = root.child(layers);
        }
        let install_focus = |root, cx: &mut Context<Self>| {
            self.focus
                .install(root, |shell: &mut Shell| &mut shell.focus, cx)
        };
        let root = if self.overlays_first {
            install_focus(self.overlays.install(root, cx), cx)
        } else {
            self.overlays.install(install_focus(root, cx), cx)
        };
        let escaped = self.escaped.clone();
        div()
            .size_full()
            .on_action(move |_: &DismissOverlay, _, _| escaped.set(escaped.get() + 1))
            .child(root)
    }
}

/// Opens the shell on a 1280x800 window with the real keymaps and the `Theme` global from
/// `opts`, and lets the first frames land. With `focus_first`, Tabs onto `base.open`.
pub(crate) fn open(
    cx: &mut TestAppContext,
    opts: HarnessOpts,
) -> (WindowHandle<Shell>, Entity<Shell>) {
    let window = cx.update(|cx| {
        bind_focus_keys(cx);
        bind_overlay_keys(cx);
        Theme::set_global(Theme::new(opts.theme), cx);
        let (width, height) = opts.window_size.unwrap_or((1280., 800.));
        let bounds = gpui::Bounds {
            origin: gpui::Point::default(),
            size: size(px(width), px(height)),
        };
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| {
                cx.new(|cx| {
                    let announced = Announced::default();
                    let overlays =
                        Overlays::new(cx).with_announcer(RecordingAnnouncer(announced.clone()), cx);
                    overlays.attach(window, cx, |shell: &mut Shell| &mut shell.focus);
                    Shell {
                        focus: FocusLayer::new("library", cx),
                        overlays_first: opts.overlays_first,
                        nested_menus: opts.nested_menus,
                        tooltip: Tooltip::new("base.tip", "Tip text"),
                        tooltip_offset: 0.0,
                        overlays,
                        renders: Rc::default(),
                        escaped: Rc::default(),
                        menu_items: Rc::new(RefCell::new(default_menu())),
                        selected: Rc::default(),
                        announced,
                    }
                })
            },
        )
        .expect("open window")
    });
    cx.run_until_parked();
    let view = window.root(cx).expect("root view");
    if opts.focus_first {
        keys(window, cx, "tab");
    }
    (window, view)
}

/// Presses `keys` (space-separated keystrokes) through the real keymap, then parks.
pub(crate) fn keys(window: WindowHandle<Shell>, cx: &mut TestAppContext, keys: &str) {
    cx.simulate_keystrokes(window.into(), keys);
    cx.run_until_parked();
}

/// The id the focus layer considers focused.
pub(crate) fn focused(view: &Entity<Shell>, cx: &mut TestAppContext) -> Option<String> {
    view.read_with(cx, |shell, _| {
        shell
            .focus
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    })
}

/// Whether gpui focus really sits on the control `id` (a `&'static str` or an owned overlay id);
/// assert it next to [`focused`].
pub(crate) fn gpui_focused(
    window: WindowHandle<Shell>,
    cx: &mut TestAppContext,
    id: impl Into<FocusId>,
) -> bool {
    let id = id.into();
    window
        .update(cx, |shell, window, cx| {
            shell.focus.handle(&id, cx).is_focused(window)
        })
        .unwrap()
}

/// Runs `f` on the shell with its window, then redraws. `view` is the shell's entity, taken for
/// symmetry with the other helpers: the window update already holds the root view.
pub(crate) fn update<R>(
    _view: &Entity<Shell>,
    window: WindowHandle<Shell>,
    cx: &mut TestAppContext,
    f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
) -> R {
    let out = window
        .update(cx, |shell, window, cx| {
            let out = f(shell, window, cx);
            cx.notify();
            out
        })
        .unwrap();
    cx.run_until_parked();
    out
}

/// Moves the fake executor clock by `by` and runs everything that became due. `run_until_parked`
/// alone never advances the clock, and `block_on` would jump it, so every timer test goes here.
pub(crate) fn advance(cx: &mut TestAppContext, by: Duration) {
    cx.executor().advance_clock(by);
    cx.run_until_parked();
}

/// A context for mouse input (`simulate_click`, `simulate_mouse_move`), which only
/// [`VisualTestContext`] has.
pub(crate) fn visual(window: WindowHandle<Shell>, cx: &TestAppContext) -> VisualTestContext {
    VisualTestContext::from_window(window.into(), cx)
}

/// Opens a confirm with `spec` and records its answer: `None` while it is open, then
/// `Some(answer)`. The answer is awaited with `cx.spawn`, never `block_on`, so the fake clock
/// stays under the test's control.
pub(crate) fn spawn_confirm(
    view: &Entity<Shell>,
    window: WindowHandle<Shell>,
    cx: &mut TestAppContext,
    spec: ConfirmSpec,
) -> Rc<Cell<Option<bool>>> {
    let confirmation = update(view, window, cx, |shell, _, cx| {
        shell.overlays.confirm(spec, cx)
    });
    let answer = Rc::new(Cell::new(None));
    let slot = answer.clone();
    cx.spawn(async move |_| slot.set(Some(confirmation.await)))
        .detach();
    cx.run_until_parked();
    answer
}

/// The rect the control `id` registered in the last frame, in window coordinates.
pub(crate) fn rect_of(
    view: &Entity<Shell>,
    cx: &mut TestAppContext,
    id: impl Into<FocusId>,
) -> Option<Rect> {
    let id = id.into();
    view.read_with(cx, |shell, _| {
        let registry = shell.focus.registry();
        let frame = registry.frame();
        frame.get(&id).map(|item| item.rect)
    })
}

#[gpui::test]
fn tab_lands_on_the_first_base_control_and_its_rect_is_registered(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    assert_eq!(focused(&view, cx), None, "a fresh window focuses nothing");

    keys(window, cx, "tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("base.open"));
    assert!(gpui_focused(window, cx, "base.open"));
    for id in ["base.open", "base.other", "base.card", "base.tip"] {
        let rect = rect_of(&view, cx, id).unwrap_or_else(|| panic!("{id} registered a rect"));
        assert!(rect.width > 0.0 && rect.height > 0.0, "{id} has a size");
    }
    assert!(view.read_with(cx, |shell, _| shell.renders.get()) > 0);
}

#[gpui::test]
fn the_helpers_drive_confirms_the_clock_the_mouse_and_the_announcer(cx: &mut TestAppContext) {
    let (window, view) = open(
        cx,
        HarnessOpts {
            focus_first: true,
            ..HarnessOpts::default()
        },
    );

    let answer = spawn_confirm(
        &view,
        window,
        cx,
        ConfirmSpec::destructive("Delete", "Sure?", "Delete"),
    );
    assert_eq!(answer.get(), None, "the confirm is open");
    keys(window, cx, "escape");
    assert_eq!(answer.get(), Some(false), "Escape resolves a confirm false");

    update(&view, window, cx, |shell, _, cx| {
        shell
            .overlays
            .toast(crate::overlay::ToastSpec::info("Saved"), cx);
    });
    assert_eq!(
        view.read_with(cx, |shell, _| shell.announced.borrow().clone()),
        [
            ("Delete".to_owned(), Politeness::Assertive),
            ("Saved".to_owned(), Politeness::Polite)
        ],
        "the destructive confirm announced first, then the toast"
    );
    let renders = view.read_with(cx, |shell, _| shell.renders.get());
    advance(cx, Duration::from_secs(6));
    assert!(
        view.read_with(cx, |shell, _| shell.renders.get()) > renders,
        "the toast expiry redraws"
    );

    let other = rect_of(&view, cx, "base.other").expect("base.other registered");
    let mut visual = visual(window, cx);
    visual.simulate_click(
        gpui::point(
            px(other.x + other.width / 2.0),
            px(other.y + other.height / 2.0),
        ),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(focused(&view, cx).as_deref(), Some("base.other"));
    assert!(gpui_focused(window, cx, "base.other"));
}
