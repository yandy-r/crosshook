//! The accessibility gallery (debug feature `gallery`): one control of each kind with its state,
//! a sidebar, cards, a log and the two live regions, for checking the tree with a screen reader
//! (`docs/internal/native-parity/a11y-orca.md`) and in `a11y::tests`.
//!
//! ```sh
//! cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets \
//!     --features gallery --example a11y_gallery
//! ```

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{
    canvas, div, px, rgb, AnyElement, App, Context, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, WeakEntity, Window,
};

use super::{Announcer, LogA11y, LogRow};
use crate::focus::{bind_keys, A11y, FocusLayer, Focusable, Role, Zone};
use crate::overlay::{self, ModalSpec, Overlays, ToastSpec};
use crate::theme::Theme;

/// The sidebar routes.
pub const ROUTES: [&str; 3] = ["Library", "Profiles", "Settings"];
/// The Proton versions the select cycles through.
const PROTONS: [&str; 2] = ["GE-Proton10-4", "Proton Experimental"];
/// The game cards.
pub const CARDS: [&str; 3] = ["Elden Ring", "Hades II", "Cyberpunk 2077"];
/// What the announce buttons say.
pub const POLITE_MESSAGE: &str = "Download finished";
pub const ASSERTIVE_MESSAGE: &str = "Launch failed: trainer not found";
/// The toast the toast button shows, and the dialog the dialog button opens.
pub const TOAST_TITLE: &str = "Profile imported";
pub const DIALOG_LABEL: &str = "Delete profile";
/// Lines in the sample log; the view shows the last few.
const LOG_LINES: u64 = 200;
const LOG_VISIBLE: u64 = 4;

/// The gallery's root view.
pub struct A11yGallery {
    pub focus: FocusLayer,
    pub announcer: Announcer,
    pub overlays: Overlays,
    me: WeakEntity<A11yGallery>,
    route: usize,
    mangohud: bool,
    gamescope: bool,
    proton: usize,
    proton_open: bool,
    volume: i32,
    card: usize,
    log_bounds: Rc<RefCell<HashMap<u64, gpui::accesskit::Rect>>>,
}

type Change = fn(&mut A11yGallery, &mut App);

fn face(text: impl Into<SharedString>) -> impl IntoElement {
    div()
        .h(px(40.))
        .px(px(12.))
        .flex()
        .items_center()
        .bg(rgb(0x1f2937))
        .rounded(px(4.))
        .child(text.into())
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

impl A11yGallery {
    /// Binds the focus and overlay keys, sets the default [`Theme`] if none is set, and builds
    /// the gallery. Its toasts and alerts speak
    /// through its announcer.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        overlay::bind_keys(cx);
        // The overlays draw with the theme; a stand-alone gallery uses the default one.
        if !cx.has_global::<Theme>() {
            Theme::set_global(Theme::default(), cx);
        }
        let announcer = Announcer::new(cx);
        let overlays = Overlays::new(cx).with_announcer(announcer.clone(), cx);
        overlays.attach(window, cx, |gallery: &mut A11yGallery| &mut gallery.focus);
        Self {
            focus: FocusLayer::new("a11y-gallery", cx),
            announcer,
            overlays,
            me: cx.entity().downgrade(),
            route: 0,
            mangohud: true,
            gamescope: false,
            proton: 0,
            proton_open: false,
            volume: 5,
            card: 0,
            log_bounds: Rc::default(),
        }
    }

    /// A control whose activation runs `change` on the gallery and redraws it.
    fn control(
        &self,
        id: &'static str,
        zone: Zone,
        a11y: A11y,
        text: String,
        change: Change,
    ) -> Focusable {
        let me = self.me.clone();
        Focusable::new(id, zone, a11y, face(text)).on_activate(move |_, cx| {
            me.update(cx, |gallery, cx| {
                change(gallery, cx);
                cx.notify();
            })
            .ok();
        })
    }

    fn sidebar(&self) -> Vec<Focusable> {
        const CHANGES: [Change; 3] = [|g, _| g.route = 0, |g, _| g.route = 1, |g, _| g.route = 2];
        const IDS: [&str; 3] = ["nav.library", "nav.profiles", "nav.settings"];
        (0..ROUTES.len())
            .map(|i| {
                let a11y = A11y::new(Role::Tab, ROUTES[i])
                    .selected(self.route == i)
                    .position(i + 1, ROUTES.len());
                self.control(IDS[i], Zone::Sidebar, a11y, ROUTES[i].into(), CHANGES[i])
            })
            .collect()
    }

    fn controls(&self) -> Vec<Focusable> {
        let proton = PROTONS[self.proton];
        let me = self.me.clone();
        let volume = Focusable::new(
            "volume",
            Zone::Content,
            A11y::new(Role::Slider, "Volume").range(f64::from(self.volume), 0.0, 10.0, 1.0),
            face(format!("Volume: {}", self.volume)),
        )
        .on_step(move |step, _, cx| {
            me.update(cx, |g, cx| {
                g.volume = (g.volume + step).clamp(0, 10);
                cx.notify();
            })
            .ok();
        });
        vec![
            self.control(
                "save",
                Zone::Content,
                A11y::new(Role::Button, "Save"),
                "Save".into(),
                |g, cx| {
                    g.announcer.polite("Profile saved", cx);
                },
            ),
            self.control(
                "launch",
                Zone::Content,
                A11y::new(Role::Button, "Launch").description("Select a game first"),
                "Launch".into(),
                |_, _| {},
            )
            .disabled(true),
            self.control(
                "mangohud",
                Zone::Content,
                A11y::new(Role::Checkbox, "Use MangoHud").checked(self.mangohud),
                format!("[{}] Use MangoHud", if self.mangohud { "x" } else { " " }),
                |g, _| g.mangohud = !g.mangohud,
            ),
            self.control(
                "gamescope",
                Zone::Content,
                A11y::new(Role::Switch, "Gamescope").checked(self.gamescope),
                format!("Gamescope: {}", on_off(self.gamescope)),
                |g, _| g.gamescope = !g.gamescope,
            ),
            self.control(
                "proton",
                Zone::Content,
                A11y::new(Role::ComboBox, "Proton version")
                    .value(proton)
                    .expanded(self.proton_open),
                format!("Proton: {proton}"),
                |g, _| {
                    g.proton = (g.proton + 1) % PROTONS.len();
                    g.proton_open = !g.proton_open;
                },
            ),
            volume,
        ]
    }

    fn cards(&self) -> Vec<Focusable> {
        const CHANGES: [Change; 3] = [|g, _| g.card = 0, |g, _| g.card = 1, |g, _| g.card = 2];
        const IDS: [&str; 3] = ["card.0", "card.1", "card.2"];
        (0..CARDS.len())
            .map(|i| {
                let a11y = A11y::new(Role::ListItem, CARDS[i])
                    .selected(self.card == i)
                    .position(i + 1, CARDS.len());
                self.control(IDS[i], Zone::Content, a11y, CARDS[i].into(), CHANGES[i])
            })
            .collect()
    }

    fn announce_buttons(&self) -> Vec<Focusable> {
        vec![
            self.control(
                "announce.polite",
                Zone::Content,
                A11y::new(Role::Button, "Announce polite"),
                "Announce polite".into(),
                |g, cx| {
                    g.announcer.polite(POLITE_MESSAGE, cx);
                },
            ),
            self.control(
                "announce.assertive",
                Zone::Content,
                A11y::new(Role::Button, "Announce assertive"),
                "Announce assertive".into(),
                |g, cx| {
                    g.announcer.assertive(ASSERTIVE_MESSAGE, cx);
                },
            ),
            self.control(
                "toast",
                Zone::Content,
                A11y::new(Role::Button, "Show toast"),
                "Show toast".into(),
                |g, cx| {
                    g.overlays.toast(ToastSpec::success(TOAST_TITLE), cx);
                },
            ),
            self.control(
                "dialog",
                Zone::Content,
                A11y::new(Role::Button, "Open dialog"),
                "Open dialog".into(),
                |g, cx| g.open_dialog(cx),
            ),
        ]
    }

    /// Opens a modal with one button that closes it.
    pub fn open_dialog(&self, cx: &mut App) {
        let overlays = self.overlays.downgrade();
        let opened = self.overlays.open_modal(
            ModalSpec::new(DIALOG_LABEL),
            move |ids, focus, window, cx| {
                let overlays = overlays.clone();
                let id = ids.id;
                ids.focusable("close", A11y::new(Role::Button, "Cancel"), face("Cancel"))
                    .on_activate(move |_, cx| {
                        if let Some(overlays) = overlays.upgrade() {
                            overlays.close(id, cx);
                        }
                    })
                    .build(focus, window, cx)
            },
            cx,
        );
        debug_assert!(opened.is_some(), "the gallery opens one dialog at a time");
    }
}

fn log() -> LogA11y {
    let rows = (LOG_LINES - LOG_VISIBLE..LOG_LINES)
        .map(|line| LogRow {
            key: line,
            index: line as usize,
            text: format!("[wine] frame {line} presented").into(),
        })
        .collect();
    LogA11y::new("Launch log", rows, LOG_LINES as usize)
}

impl Render for A11yGallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let groups = [
            self.sidebar(),
            self.controls(),
            self.cards(),
            self.announce_buttons(),
        ];
        let focus = &mut self.focus;
        let [sidebar, controls, cards, announce] = groups.map(|group| {
            group
                .into_iter()
                .map(|f| f.build(focus, window, cx))
                .collect::<Vec<AnyElement>>()
        });
        let log = log();
        let row_bounds = self.log_bounds.clone();
        #[cfg(any(test, feature = "test-support"))]
        {
            let measured = row_bounds.borrow();
            let bounds = log
                .rows
                .iter()
                .filter_map(|row| measured.get(&row.key).map(|bounds| (row.key, *bounds)))
                .collect::<Vec<_>>();
            super::snapshot::record_log("log", &log.clone().with_row_bounds(bounds), cx);
        }
        let deferred_log = log.clone();
        let deferred_bounds = row_bounds.clone();
        let log_view =
            LogA11y::apply_deferred(div().id("gallery.log"), log.label.clone(), move || {
                let measured = deferred_bounds.borrow();
                let bounds = deferred_log
                    .rows
                    .iter()
                    .filter_map(|row| measured.get(&row.key).map(|bounds| (row.key, *bounds)))
                    .collect::<Vec<_>>();
                deferred_log.with_row_bounds(bounds)
            })
            .flex()
            .flex_col()
            .p(px(8.))
            .bg(rgb(0x030712))
            .children(log.rows.into_iter().map(|row| {
                let key = row.key;
                let measured = row_bounds.clone();
                div().relative().w_full().h(px(20.)).child(row.text).child(
                    canvas(
                        move |bounds, window, _| {
                            measured.borrow_mut().insert(
                                key,
                                super::rect_from_bounds(bounds, window.scale_factor()),
                            );
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
            }));
        let row = |items: Vec<AnyElement>| div().flex().flex_wrap().gap(px(12.)).children(items);
        let content = div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(row(controls))
            .child(row(cards))
            .child(row(announce))
            .child(log_view);
        let mut root = div()
            .size_full()
            .p(px(24.))
            .flex()
            .gap(px(40.))
            .bg(rgb(0x111827))
            .text_color(rgb(0xf9fafb))
            .text_size(px(16.))
            .child(div().flex().flex_col().gap(px(12.)).children(sidebar))
            .child(content)
            .child(self.announcer.view());
        if let Some(layers) = self.overlays.render(&mut self.focus, window, cx) {
            root = root.child(layers);
        }
        let root = self
            .focus
            .install(root, |g: &mut A11yGallery| &mut g.focus, cx);
        self.overlays.install(root, cx)
    }
}
