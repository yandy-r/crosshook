//! A gallery of every focusable role in a sidebar / content / inspector layout, plus a dialog,
//! for walking the focus layer on a real display with the keyboard.
//!
//! ```sh
//! cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets --example focus_gallery
//! ```
//!
//! Every focus change, activation and slider step is printed to stdout (`focus <id>`,
//! `activate <id>`, `step volume <n>`), so a walkthrough can be checked against a log as well as
//! by eye.

use crosshook_widgets::focus::{
    bind_keys, A11y, FocusId, FocusLayer, Focusable, ModalZone, Role, Zone,
};
use gpui::{
    div, prelude::FluentBuilder as _, px, rgb, size, AnyElement, App, AppContext as _, Bounds,
    Context, Entity, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    WeakEntity, Window, WindowBounds, WindowOptions,
};

const PROTONS: [&str; 3] = ["GE-Proton10-4", "Proton 10.0", "Proton Experimental"];
const CARDS: [&str; 6] = ["card.0", "card.1", "card.2", "card.3", "card.4", "card.5"];

struct Gallery {
    focus: FocusLayer,
    me: WeakEntity<Gallery>,
    printed: Option<FocusId>,
    gamescope: bool,
    mangohud: bool,
    proton: usize,
    volume: i32,
    high_quality: bool,
    dialog: bool,
    last: &'static str,
}

type Action = fn(&mut Gallery, &mut Window, &mut Context<Gallery>);

fn label(text: impl Into<SharedString>, width: f32) -> impl IntoElement {
    div()
        .w(px(width))
        .h(px(44.))
        .px(px(10.))
        .flex()
        .items_center()
        .bg(rgb(0x1f2937))
        .rounded(px(4.))
        .child(text.into())
}

impl Gallery {
    /// A control whose activation prints its id, then runs `action` on the view.
    fn control(
        &self,
        id: &'static str,
        zone: Zone,
        role: Role,
        text: String,
        action: Action,
    ) -> Focusable {
        let me = self.me.clone();
        let width = 60. + text.len() as f32 * 10.;
        Focusable::new(id, zone, A11y::new(role, text.clone()), label(text, width)).on_activate(
            move |window, cx| {
                println!("activate {id}");
                me.update(cx, |g, cx| {
                    g.last = id;
                    action(g, window, cx);
                    cx.notify();
                })
                .ok();
            },
        )
    }

    fn slider(&self) -> Focusable {
        let me = self.me.clone();
        let text = format!("Volume: {}", self.volume);
        Focusable::new(
            "volume",
            Zone::Content,
            A11y::new(Role::Slider, "Volume"),
            label(text, 180.),
        )
        .on_step(move |step, _, cx| {
            me.update(cx, |g, cx| {
                g.volume = (g.volume + step).clamp(0, 10);
                println!("step volume {}", g.volume);
                cx.notify();
            })
            .ok();
        })
    }

    fn print_focus(&mut self) {
        let focused = self.focus.zones().focused().cloned();
        if focused != self.printed {
            if let Some(id) = &focused {
                println!("focus {id}");
            }
            self.printed = focused;
        }
    }
}

fn check(on: bool) -> &'static str {
    if on {
        "x"
    } else {
        " "
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        self.print_focus();
        let nav = |g: &Self, id: &'static str| {
            g.control(
                id,
                Zone::Sidebar,
                Role::Link,
                id.trim_start_matches("nav.").into(),
                |_, _, _| {},
            )
        };
        let sidebar = [
            nav(self, "nav.library"),
            nav(self, "nav.profiles"),
            nav(self, "nav.settings"),
        ];
        let row1 = [
            self.control(
                "launch",
                Zone::Content,
                Role::Button,
                "Launch".into(),
                |_, _, _| {},
            ),
            self.control(
                "gamescope",
                Zone::Content,
                Role::Checkbox,
                format!("[{}] Gamescope", check(self.gamescope)),
                |g, _, _| g.gamescope = !g.gamescope,
            ),
            self.control(
                "mangohud",
                Zone::Content,
                Role::Switch,
                format!("MangoHud: {}", if self.mangohud { "on" } else { "off" }),
                |g, _, _| g.mangohud = !g.mangohud,
            ),
            self.control(
                "proton",
                Zone::Content,
                Role::ComboBox,
                format!("Proton: {}", PROTONS[self.proton]),
                |g, _, _| g.proton = (g.proton + 1) % PROTONS.len(),
            ),
        ];
        // A slider keeps Left and Right for its value, so it gets a row of its own.
        let slider = self.slider();
        let row2 = [
            self.control(
                "search",
                Zone::Content,
                Role::TextInput,
                "Search...".into(),
                |_, _, _| {},
            ),
            self.control(
                "quality.low",
                Zone::Content,
                Role::Radio,
                format!("({}) Low", check(!self.high_quality)),
                |g, _, _| g.high_quality = false,
            ),
            self.control(
                "quality.high",
                Zone::Content,
                Role::Radio,
                format!("({}) High", check(self.high_quality)),
                |g, _, _| g.high_quality = true,
            ),
        ];
        let cards: Vec<Focusable> = CARDS
            .iter()
            .enumerate()
            .map(|(i, id)| {
                self.control(
                    id,
                    Zone::Content,
                    Role::ListItem,
                    format!("Game {i}"),
                    |_, _, _| {},
                )
            })
            .collect();
        let opener = self.control(
            "open-dialog",
            Zone::Content,
            Role::Button,
            "Open dialog".into(),
            |g, window, cx| {
                g.dialog = true;
                g.focus.open_modal(ModalZone::Overlay, 0, window, cx);
            },
        );
        let inspector = [
            self.control(
                "inspector.edit",
                Zone::Inspector,
                Role::Button,
                "Edit".into(),
                |_, _, _| {},
            ),
            self.control(
                "inspector.delete",
                Zone::Inspector,
                Role::Button,
                "Delete".into(),
                |_, _, _| {},
            ),
        ];
        let close: Action = |g, window, cx| {
            g.dialog = false;
            g.focus.close_modal(window, cx);
        };
        let dialog = self.dialog.then(|| {
            [
                self.control("dialog.ok", Zone::Overlay, Role::Button, "OK".into(), close),
                self.control(
                    "dialog.cancel",
                    Zone::Overlay,
                    Role::Button,
                    "Cancel".into(),
                    close,
                ),
            ]
        });

        let focus = &mut self.focus;
        let mut build = |items: Vec<Focusable>| -> Vec<AnyElement> {
            items
                .into_iter()
                .map(|f| f.build(focus, window, cx))
                .collect()
        };
        // Built in Tab order: sidebar, content, inspector, dialog.
        let sidebar = build(sidebar.into());
        let row1 = build(row1.into());
        let slider = build(vec![slider]);
        let row2 = build(row2.into());
        let cards = build(cards);
        let opener = build(vec![opener]);
        let inspector = build(inspector.into());
        let dialog = dialog.map(|d| build(d.into()));

        let row = |items: Vec<AnyElement>| div().flex().gap(px(16.)).children(items);
        let mut cards = cards.into_iter();
        let grid1 = row(cards.by_ref().take(3).collect());
        let grid2 = row(cards.collect());
        let content = div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(row(row1))
            .child(row(slider))
            .child(row(row2))
            .child(grid1)
            .child(grid2)
            .child(row(opener))
            .child(format!("last activated: {}", self.last));
        let root = div()
            .size_full()
            .p(px(24.))
            .flex()
            .gap(px(48.))
            .bg(rgb(0x111827))
            .text_color(rgb(0xf9fafb))
            .text_size(px(18.))
            .child(div().flex().flex_col().gap(px(12.)).children(sidebar))
            .child(content)
            .child(div().flex().flex_col().gap(px(12.)).children(inspector))
            .when_some(dialog, |root, buttons| {
                root.child(
                    div()
                        .absolute()
                        .top(px(260.))
                        .left(px(420.))
                        .p(px(24.))
                        .bg(rgb(0x374151))
                        .rounded(px(8.))
                        .flex()
                        .gap(px(16.))
                        .children(buttons),
                )
            });
        self.focus.install(root, |g: &mut Gallery| &mut g.focus, cx)
    }
}

fn open(cx: &mut App) -> Entity<Gallery> {
    let bounds = Bounds::centered(None, size(px(1400.), px(800.)), cx);
    let window = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some("crosshook-focus-gallery".into()),
                ..WindowOptions::default()
            },
            |_, cx| {
                cx.new(|cx| Gallery {
                    focus: FocusLayer::new("gallery", cx),
                    me: cx.entity().downgrade(),
                    printed: None,
                    gamescope: false,
                    mangohud: false,
                    proton: 0,
                    volume: 5,
                    high_quality: false,
                    dialog: false,
                    last: "-",
                })
            },
        )
        .expect("open the gallery window");
    window.root(cx).expect("gallery view")
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        bind_keys(cx);
        open(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
