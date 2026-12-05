//! A gallery of every overlay (modals, confirms, an alert, a popover, context menus, toasts and a
//! tooltip) for walking the overlay layer on a real display with the keyboard and the mouse.
//!
//! ```sh
//! cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets --example overlay_gallery
//! ```
//!
//! Events are printed to stdout, so a walkthrough can be checked against a log as well as by eye:
//!
//! - `open <name>` and `close <name> <id> <reason>` for overlay transitions.
//! - `confirm <bool> <reason>` and `alert <bool> <reason>` for dialog answers.
//! - `select <id>`, `toast <n> shown`, `toast <n> action <id>`, `toast <n> closed <reason>`,
//!   and `focus <id>` for the selected item, toast lifecycle and focus changes.
//!
//! Use it to check: a destructive confirm opens on Cancel and ignores Enter for a moment; Escape
//! closes only the top modal and focus returns to its opener; Shift+F10 or Menu opens a card's
//! menu inside the window from every corner; hovering a toast pauses it; the tooltip shows after
//! about 300 ms on keyboard focus, about 500 ms under the pointer, and never in controller mode.

#[path = "overlay_gallery/actions.rs"]
mod actions;
mod gallery_common;

use crosshook_widgets::focus::{
    bind_keys as bind_focus_keys, A11y, FocusId, FocusLayer, Focusable, Role, Zone,
};
use crosshook_widgets::icons::IconAssets;
use crosshook_widgets::overlay::{
    bind_keys as bind_overlay_keys, context_menu, MenuItem, ModalCx, Overlays, ToastSpec, Tooltip,
};
use crosshook_widgets::theme::styles::{
    button, surface, text, ButtonSize, ButtonVariant, SurfaceKind, TextRole,
};
use crosshook_widgets::theme::{fonts, Theme, ThemeOptions};
use gpui::{
    div, px, size, AnyElement, App, AppContext as _, Bounds, Context, Div, Entity,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, Styled as _,
    WeakEntity, Window, WindowBounds, WindowOptions,
};

/// Gap between controls and rows, in logical pixels.
const GAP: f32 = 12.0;

/// Distance of a context-menu card from the window edge, in logical pixels.
const CORNER_INSET: f32 = 16.0;

/// Size of a context-menu card, in logical pixels.
const CARD_SIZE: (f32, f32) = (220.0, 80.0);

/// The root view: the focus layer, the overlay handle and the last focus printed.
struct Gallery {
    focus: FocusLayer,
    overlays: Overlays,
    me: WeakEntity<Gallery>,
    printed: Option<FocusId>,
    tooltip: Tooltip,
}

/// A weak handle to the root view. Overlay content lives in the host, so it must not hold the
/// root (or the `Overlays`) strongly: it reaches them through this.
#[derive(Clone)]
struct Gate(WeakEntity<Gallery>);

impl Gate {
    fn with(&self, cx: &mut App, f: impl FnOnce(&Gallery, &mut App)) {
        self.0.update(cx, |gallery, cx| f(gallery, cx)).ok();
    }
}

/// Builds the controls of one frame, in Tab order.
struct Ui<'a> {
    theme: Theme,
    focus: &'a mut FocusLayer,
    window: &'a mut Window,
    cx: &'a mut App,
}

impl<'a> Ui<'a> {
    fn new(focus: &'a mut FocusLayer, window: &'a mut Window, cx: &'a mut App) -> Self {
        Self {
            theme: Theme::global(cx).clone(),
            focus,
            window,
            cx,
        }
    }

    fn face(&self, variant: ButtonVariant, label: &str) -> gpui::Stateful<Div> {
        button(&self.theme, variant, ButtonSize::Regular).apply(
            div()
                .id("button-face")
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(label.to_owned()),
            true,
        )
    }

    /// A button on the page that runs `on_press` when activated.
    fn button(
        &mut self,
        id: &'static str,
        label: &str,
        variant: ButtonVariant,
        on_press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AnyElement {
        Focusable::new(
            id,
            Zone::Content,
            A11y::new(Role::Button, label.to_owned()),
            self.face(variant, label),
        )
        .on_activate(on_press)
        .build(self.focus, self.window, self.cx)
    }

    /// A button inside the overlay `mcx`, trapped with it.
    fn modal_button(
        &mut self,
        mcx: &ModalCx,
        suffix: &str,
        label: &str,
        variant: ButtonVariant,
        on_press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AnyElement {
        mcx.focusable(
            suffix,
            A11y::new(Role::Button, label.to_owned()),
            self.face(variant, label),
        )
        .on_activate(on_press)
        .build(self.focus, self.window, self.cx)
    }

    /// A card that owns a context menu: it must hold a focusable for the keyboard to reach it.
    fn card(&mut self, id: &'static str) -> AnyElement {
        let (width, height) = CARD_SIZE;
        let face = surface(&self.theme, SurfaceKind::Card)
            .apply(div().w(px(width)).h(px(height)))
            .flex()
            .items_center()
            .justify_center()
            .child("Right-click or Shift+F10");
        Focusable::new(
            id,
            Zone::Content,
            A11y::new(Role::Button, format!("Menu card {id}")),
            face,
        )
        .build(self.focus, self.window, self.cx)
    }

    /// The content of a dialog or popover: a heading, a line of text and a row of buttons.
    fn panel(&self, title: &str, body: &str, buttons: Vec<AnyElement>) -> AnyElement {
        let theme = &self.theme;
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(GAP))
            .child(line(theme, TextRole::Heading, title))
            .child(line(theme, TextRole::Muted, body))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.spacing(GAP))
                    .children(buttons),
            )
            .into_any_element()
    }
}

/// One line of text in `role`.
fn line(theme: &Theme, role: TextRole, content: &str) -> Div {
    text(theme, role).apply(div()).child(content.to_owned())
}

/// A titled row of controls.
fn section(theme: &Theme, title: &str, controls: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(theme.spacing(GAP))
        .child(line(theme, TextRole::Eyebrow, title))
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(theme.spacing(GAP))
                .children(controls),
        )
}

/// The items of every card's menu.
fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::action("open", "Open").shortcut("Enter"),
        MenuItem::action("rename", "Rename").shortcut("F2"),
        MenuItem::action("share", "Share").disabled(),
        MenuItem::separator(),
        MenuItem::action("delete", "Delete").destructive(),
    ]
}

/// Applies `change` to the theme options and returns the new options. Reduced motion also goes
/// to gpui, the way an app wires its setting.
fn update_options(cx: &mut App, change: impl FnOnce(&mut ThemeOptions)) -> ThemeOptions {
    let theme = Theme::global(cx);
    let mut options = *theme.options();
    change(&mut options);
    let next = theme.with_options(options);
    cx.set_reduce_motion(options.reduced_motion);
    Theme::set_global(next, cx);
    cx.refresh_windows();
    options
}

/// What a control does on the root view.
type Action = fn(&Gallery, &mut App);

/// One page control: focus id, label and action.
type Entry = (&'static str, &'static str, Action);

#[rustfmt::skip]
const DIALOGS: [Entry; 5] = [
    ("open.modal", "Modal", |g, cx| g.open_modal(false, cx)),
    ("open.confirm", "Confirm", |g, cx| g.open_confirm(false, cx)),
    ("open.destructive", "Destructive confirm", |g, cx| g.open_confirm(true, cx)),
    ("open.alert", "Alert", Gallery::open_alert),
    ("open.popover", "Popover", Gallery::open_popover),
];

#[rustfmt::skip]
const TOASTS: [Entry; 5] = [
    ("toast.info", "Info", |g, cx| g.toast(ToastSpec::info("Info"), cx)),
    ("toast.success", "Success", |g, cx| g.toast(ToastSpec::success("Success"), cx)),
    ("toast.warning", "Warning", |g, cx| g.toast(ToastSpec::warning("Warning"), cx)),
    ("toast.error", "Error (sticky)", |g, cx| g.toast(ToastSpec::error("Error"), cx)),
    ("toast.action", "With action", |g, cx| {
        let id = g.overlays.toast_with_action(
            ToastSpec::info("Profile deleted"),
            "undo",
            "Undo",
            |id, action, _, _| println!("toast {} action {action}", id.0),
            cx,
        );
        println!("toast {} shown", id.0);
    }),
];

/// The page controls of `entries`, each running its action on the root view.
fn controls(ui: &mut Ui, gate: &Gate, entries: &[Entry]) -> Vec<AnyElement> {
    entries
        .iter()
        .map(|&(id, label, action)| {
            let gate = gate.clone();
            ui.button(id, label, ButtonVariant::Secondary, move |_, cx| {
                gate.with(cx, action);
            })
        })
        .collect()
}

/// The reduced-motion and controller-mode switches: each replaces the `Theme` global.
fn toggles(ui: &mut Ui) -> Vec<AnyElement> {
    let options = *ui.theme.options();
    let secondary = ButtonVariant::Secondary;
    let motion = format!("Reduced motion: {}", options.reduced_motion);
    let controller = format!("Controller mode: {}", options.controller_mode);
    vec![
        ui.button("toggle.motion", &motion, secondary, |_, cx| {
            let o = update_options(cx, |o| o.reduced_motion = !o.reduced_motion);
            println!("reduced motion {}", o.reduced_motion);
        }),
        ui.button("toggle.controller", &controller, secondary, |_, cx| {
            let o = update_options(cx, |o| o.controller_mode = !o.controller_mode);
            println!("controller mode {}", o.controller_mode);
        }),
    ]
}

/// A context-menu card pinned to `corner` of the window.
fn corner_card(
    ui: &mut Ui,
    overlays: &Overlays,
    (id, place): (&'static str, fn(Div, Pixels) -> Div),
) -> AnyElement {
    let card = ui.card(id);
    let menu = context_menu(
        overlays,
        id,
        card,
        move |_, _| {
            println!("open menu {id}");
            menu_items()
        },
        |item, _, _| println!("select {item}"),
    );
    place(div().absolute(), px(CORNER_INSET))
        .child(menu)
        .into_any_element()
}

const CORNERS: [(&str, fn(Div, Pixels) -> Div); 4] = [
    ("card.top-left", |el, inset| el.top(inset).left(inset)),
    ("card.top-right", |el, inset| el.top(inset).right(inset)),
    ("card.bottom-left", |el, inset| el.bottom(inset).left(inset)),
    ("card.bottom-right", |el, inset| {
        el.bottom(inset).right(inset)
    }),
];

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        Theme::sync_viewport(window, cx);
        gallery_common::print_focus(&self.focus, &mut self.printed);
        let (gate, overlays) = (self.gate(), self.overlays.clone());
        let mut ui = Ui::new(&mut self.focus, window, cx);

        let dialogs = controls(&mut ui, &gate, &DIALOGS);
        let toasts = controls(&mut ui, &gate, &TOASTS);
        let probe = Focusable::new(
            "tooltip",
            Zone::Content,
            A11y::new(Role::Button, "Tooltip"),
            ui.face(ButtonVariant::Ghost, "Tooltip"),
        );
        let tooltip = self
            .tooltip
            .wrap_focusable(&overlays, probe, ui.focus, ui.window, ui.cx);
        let mut theme_row = vec![tooltip];
        theme_row.extend(toggles(&mut ui));
        let cards: Vec<AnyElement> = CORNERS
            .iter()
            .map(|&corner| corner_card(&mut ui, &overlays, corner))
            .collect();

        let theme = ui.theme.clone();
        let page = surface(&theme, SurfaceKind::Page)
            .apply(div().relative().size_full())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(theme.spacing(GAP * 2.0))
            .child(section(&theme, "Dialogs", dialogs))
            .child(section(&theme, "Toasts", toasts))
            .child(section(&theme, "Tooltip and theme", theme_row))
            .children(cards);
        let mut page = text(&theme, TextRole::Body).apply(page);
        if let Some(layers) = overlays.render(&mut self.focus, window, cx) {
            page = page.child(layers);
        }
        let root = self
            .focus
            .install(page, |gallery: &mut Gallery| &mut gallery.focus, cx);
        overlays.install(root, cx)
    }
}

fn open(cx: &mut App) -> Entity<Gallery> {
    let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
    let window = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some("crosshook-overlay-gallery".into()),
                ..WindowOptions::default()
            },
            |window, cx| {
                cx.new(|cx| {
                    let overlays = Overlays::new(cx);
                    overlays.attach(window, cx, |gallery: &mut Gallery| &mut gallery.focus);
                    overlays.on_toast_closed(
                        |id, reason, _, _| println!("toast {} closed {reason:?}", id.0),
                        cx,
                    );
                    overlays.on_menu_closed(
                        |id, reason, _, _| println!("close menu {} {reason:?}", id.get()),
                        cx,
                    );
                    Gallery {
                        tooltip: Tooltip::new(
                            "tooltip",
                            "Shows after a delay, never in controller mode",
                        ),
                        focus: FocusLayer::new("overlay-gallery", cx),
                        overlays,
                        me: cx.entity().downgrade(),
                        printed: None,
                    }
                })
            },
        )
        .expect("open the gallery window");
    window.root(cx).expect("gallery view")
}

fn main() {
    gpui_platform::application()
        .with_assets(IconAssets::icons_only())
        .run(|cx: &mut App| {
            if let Err(error) = fonts::register(cx) {
                eprintln!("could not register the embedded fonts: {error}");
            }
            bind_focus_keys(cx);
            bind_overlay_keys(cx);
            Theme::set_global(Theme::new(ThemeOptions::default()), cx);
            open(cx);
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            cx.activate(true);
        });
}
