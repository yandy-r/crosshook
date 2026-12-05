//! The test host of the banner widgets: the shell's nag board over a
//! scripted port, with the focus layer and the overlays, rendering what a
//! page does (the banners, then the page's own first control).

use std::cell::RefCell;
use std::future::pending;
use std::rc::Rc;

use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::nags::{NagId, NagInputs, PlatformLive, Surface};
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::overlay::{Announcer, Overlays, Politeness};
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, TestAppContext, Window,
};

use super::{nags, platform_banner};
use crate::bridge::{LocalFuture, NagsPort};
use crate::platform::links::{ExternalLinks, LinkOpenError};
use crate::screens::nag_board::fake::{FakePort, Script};
use crate::screens::nag_board::{NagBoard, NagBoardHost};
use crate::testing::{self, Simulator};

/// Focus id of the host's one page control, built after the banners as a
/// page builds its own controls.
pub(super) const PAGE_BUTTON_ID: &str = "page.button";

/// What the host renders, as a page would.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    /// The Library: the umu nag and the Steam Deck caveats.
    Library,
    /// Host tools: every nag.
    HostTools,
    /// The launch area, for a launch resolved to `method`.
    Launch(Option<LaunchMethod>),
    /// Settings: no nag.
    Settings,
    /// The platform status strip and the nested-gamescope notice.
    Platform,
}

impl Page {
    /// The nag surface of the page; `None` for the platform banners.
    fn surface(self) -> Option<(Surface, Option<LaunchMethod>)> {
        match self {
            Self::Library => Some((Surface::Library, None)),
            Self::HostTools => Some((Surface::HostTools, None)),
            Self::Launch(method) => Some((Surface::Launch, method)),
            Self::Settings => Some((Surface::Settings, None)),
            Self::Platform => None,
        }
    }
}

/// What the host's live regions were told, in order.
#[derive(Clone, Default)]
pub(super) struct Recording(pub(super) Rc<RefCell<Vec<(String, Politeness)>>>);

impl Announcer for Recording {
    fn announce(&self, message: &str, politeness: Politeness, _: &mut gpui::App) {
        self.0.borrow_mut().push((message.to_owned(), politeness));
    }
}

/// The root view the banners live in: the overlays, rendered the way the
/// shell renders them, and the board it observes.
pub(super) struct Harness {
    /// The board the banners render from.
    pub(super) board: Entity<NagBoard>,
    /// What the page shows.
    pub(super) page: Page,
    focus: FocusLayer,
    overlays: Overlays,
    announced: Rc<RefCell<Vec<(String, Politeness)>>>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let theme = Theme::global(cx).clone();
        let mut content = Vec::new();
        match self.page.surface() {
            Some((surface, method)) => content.extend(nags::stack(
                &self.board,
                surface,
                method,
                &theme,
                &mut self.focus,
                window,
                cx,
            )),
            None => {
                content.extend(platform_banner::platform(
                    &self.board,
                    &theme,
                    &mut self.focus,
                    window,
                    cx,
                ));
                content.extend(platform_banner::gamescope(
                    &self.board,
                    &theme,
                    &mut self.focus,
                    window,
                    cx,
                ));
            }
        }
        // The page's own first control, built after the banners.
        let face = styles::button(&theme, ButtonVariant::Primary, ButtonSize::Regular)
            .apply(div().id("button-face"), true)
            .flex()
            .items_center()
            .child("Page action");
        content.push(
            Focusable::new(
                PAGE_BUTTON_ID,
                Zone::Content,
                A11y::new(Role::Button, "Page button"),
                face,
            )
            .build(&mut self.focus, window, cx),
        );
        let page = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(theme.spacing(12.0))
            .p(theme.spacing(16.0))
            .children(content);
        let layers = self.overlays.render(&mut self.focus, window, cx);
        let root = div().size_full().child(page).children(layers);
        let root = self.focus.install(root, |h: &mut Self| &mut h.focus, cx);
        self.overlays.install(root, cx)
    }
}

/// A link backend that records every link it is asked to open and answers
/// with `answer`, the way the bridge's allow-listed portal backend would.
pub(super) struct FakeLinks {
    /// The links asked for, in order.
    pub(super) opened: RefCell<Vec<String>>,
    /// What every open answers.
    pub(super) answer: Result<(), LinkOpenError>,
}

impl FakeLinks {
    /// A backend whose every open answers `answer`.
    pub(super) fn answering(answer: Result<(), LinkOpenError>) -> Rc<Self> {
        Rc::new(Self {
            opened: RefCell::default(),
            answer,
        })
    }

    /// The links asked for so far, in order.
    pub(super) fn opened(&self) -> Vec<String> {
        self.opened.borrow().clone()
    }
}

impl ExternalLinks for FakeLinks {
    fn open(&self, url: String, _: &mut gpui::App) -> LocalFuture<Result<(), LinkOpenError>> {
        self.opened.borrow_mut().push(url);
        let answer = self.answer;
        Box::pin(async move { answer })
    }
}

/// Opens the host on `page` over `port`, with no link backend, so no banner
/// offers Open documentation. The first frame is drawn, so a port that
/// answers at once has already answered.
pub(super) fn open(
    cx: &mut TestAppContext,
    page: Page,
    port: Rc<dyn NagsPort>,
) -> (Simulator, Entity<Harness>, Entity<NagBoard>) {
    open_with_links(cx, page, port, None)
}

/// [`open`] with `links` as the board's link backend.
pub(super) fn open_with_links(
    cx: &mut TestAppContext,
    page: Page,
    port: Rc<dyn NagsPort>,
    links: Option<Rc<dyn ExternalLinks>>,
) -> (Simulator, Entity<Harness>, Entity<NagBoard>) {
    let (sim, view) = testing::open(cx, |window, cx| {
        let announced = Recording::default();
        let overlays = Overlays::new(cx).with_announcer(announced.clone(), cx);
        let board = cx.new(|cx| {
            NagBoard::new(
                NagBoardHost {
                    port,
                    events: None,
                    links,
                },
                overlays.clone(),
                cx,
            )
        });
        cx.new(|cx| {
            overlays.attach(window, cx, |h: &mut Harness| &mut h.focus);
            cx.observe(&board, |_, _, cx| cx.notify()).detach();
            Harness {
                board,
                page,
                focus: FocusLayer::new("banner-host", cx),
                overlays,
                announced: announced.0,
            }
        })
    })
    .expect("open the banner host");
    let board = view.read_with(cx, |h, _| h.board.clone());
    (sim, view, board)
}

/// The scripted port of the board tests, behind the port trait.
pub(super) fn scripted(script: Rc<RefCell<Script>>) -> Rc<dyn NagsPort> {
    Rc::new(FakePort(script))
}

/// A port whose probe never answers: what the banners show while the first
/// probe is still running.
pub(super) struct ProbingPort;

impl NagsPort for ProbingPort {
    fn load(&self) -> LocalFuture<Result<NagInputs, ServiceError>> {
        Box::pin(pending())
    }

    fn platform(&self) -> LocalFuture<PlatformLive> {
        Box::pin(pending())
    }

    fn dismiss(&self, _: NagId) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(pending())
    }

    fn reset(&self) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(pending())
    }
}

/// Switches the page and draws it.
pub(super) fn show(view: &Entity<Harness>, sim: &Simulator, cx: &mut TestAppContext, page: Page) {
    view.update(cx, |h, cx| {
        h.page = page;
        cx.notify();
    });
    sim.render(cx);
}

/// What the live regions were told, in order.
pub(super) fn announced(
    view: &Entity<Harness>,
    cx: &mut TestAppContext,
) -> Vec<(String, Politeness)> {
    view.read_with(cx, |h, _| h.announced.borrow().clone())
}

/// The port calls so far, in order.
pub(super) fn calls(script: &Rc<RefCell<Script>>) -> Vec<&'static str> {
    script.borrow().calls.clone()
}

/// Asserts that `id` is the control holding focus.
pub(super) fn assert_focused(sim: &Simulator, cx: &mut TestAppContext, id: &'static str) {
    let focused = sim.focus_path(cx);
    assert_eq!(
        sim.find(cx, id).focused(),
        Some(true),
        "{id} should hold focus; the focus path is {focused:?}"
    );
}
