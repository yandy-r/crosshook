//! The Host Tools dashboard (M4-05, YAN-791): metrics hero, the host
//! delegation note, the status toolbar with its filters, and the tool
//! inventory with per-tool guidance and details.
//!
//! Parity oracle: Classic `HostToolsPage.tsx` and
//! `components/host-readiness/*`. State lives in [`HostToolsModel`]; this
//! module draws it and turns input into intents. The persisted snapshot is
//! read through the bridge's [`HostToolsPort`] and painted first; the live
//! readiness probe is the shell's nag board probe, so the page asks the
//! board to probe ([`Effect::Probe`]) and follows its probe state and
//! answers. Host text (names, install commands, probe output) goes through
//! the widgets text sanitizer; links go through the allow-listed
//! [`ExternalLinks`] seam and copies through the [`Clipboard`] adapter.

mod capabilities;
mod card;
mod hero;
mod inventory;
#[cfg(all(test, feature = "test-support"))]
mod tests;
#[cfg(all(test, feature = "test-support"))]
mod tests_a11y;
mod toolbar;

use std::rc::Rc;

use crosshook_view_model::host_tools::{Effect, HostToolsModel, Intent};
use crosshook_view_model::nags::{NagId, Surface};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{SelectState, TextInputState};
use crosshook_widgets::overlay::{Overlays, ToastSpec};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, ScrollHandle, StatefulInteractiveElement as _,
    Styled as _, Window,
};

use crate::bridge::host_tools::HostToolsPort;
use crate::bridge::{self};
use crate::platform::clipboard::Clipboard;
use crate::platform::links::{open_link, ExternalLinks};
use crate::screens::nag_board::NagBoard;

/// Prefix of every focus id on the page.
pub const FOCUS_PREFIX: &str = "host-tools.";
/// Focus id of the Refresh checks button: the route's default focus.
pub const REFRESH_ID: &str = "host-tools.refresh";
/// Toast once an install command is on the clipboard.
pub const COMMAND_COPIED: &str = "Command copied";
/// Toast once a tool path is on the clipboard.
pub const PATH_COPIED: &str = "Path copied";

/// What the page needs from outside the view.
#[derive(Clone)]
pub struct HostToolsHost {
    /// Reads the snapshot, the live fallback and tool details.
    pub port: Rc<dyn HostToolsPort>,
    /// The clipboard adapter (install commands, paths).
    pub clipboard: Rc<dyn Clipboard>,
    /// The allow-listed link opener (docs).
    pub links: Rc<dyn ExternalLinks>,
}

/// The page's state.
pub struct HostToolsScreen {
    model: HostToolsModel,
    host: HostToolsHost,
    board: Entity<NagBoard>,
    overlays: Overlays,
    scroll: ScrollHandle,
    search_input: Entity<TextInputState>,
    selects: [Entity<SelectState>; 2],
    /// The board's probe state already fed to the model.
    seen_probing: bool,
    /// The board's probe answers already fed to the model.
    seen_answers: u64,
}

impl HostToolsScreen {
    /// Builds the page over the shell's nag board and reads the snapshot.
    pub fn new(
        host: HostToolsHost,
        board: Entity<NagBoard>,
        overlays: Overlays,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&board, |screen, _, cx| screen.follow_probe(cx))
            .detach();
        let (seen_probing, seen_answers) = {
            let registry = board.read(cx).registry();
            (registry.is_probing(), registry.probe_answers())
        };
        let mut screen = Self {
            model: HostToolsModel::default(),
            host,
            board,
            overlays,
            scroll: ScrollHandle::new(),
            search_input: cx.new(|cx| TextInputState::new(window, cx)),
            selects: [
                cx.new(|_| SelectState::new()),
                cx.new(|_| SelectState::new()),
            ],
            seen_probing,
            seen_answers,
        };
        if seen_probing {
            screen.send(Intent::ProbeRunning(true), cx);
        }
        screen.send(Intent::Load, cx);
        screen
    }

    /// Re-reads the persisted snapshot (navigation back to the page).
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.send(Intent::Load, cx);
    }

    /// Reduces `intent` and runs its effects.
    pub fn send(&mut self, intent: Intent, cx: &mut Context<Self>) {
        let effects = bridge::stall::time_update("Host tools", || self.model.reduce(intent));
        for effect in effects {
            self.run(effect, cx);
        }
        cx.notify();
    }

    /// The view-model, for tests.
    pub fn model(&self) -> &HostToolsModel {
        &self.model
    }

    /// The page's scroller, for focus reveal.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    fn run(&mut self, effect: Effect, cx: &mut Context<Self>) {
        match effect {
            Effect::LoadCached(id) => {
                bridge::call(cx, self.host.port.cached(), move |screen, result, cx| {
                    screen.send(Intent::Loaded(id, result), cx);
                })
                .detach();
            }
            Effect::ProbeLive(id) => {
                bridge::call(cx, self.host.port.live(), move |screen, result, cx| {
                    screen.send(Intent::LiveLoaded(id, result), cx);
                })
                .detach();
            }
            Effect::ProbeDetails(tool_id) => {
                let work = self.host.port.details(tool_id.clone());
                bridge::call(cx, work, move |screen, result, cx| {
                    screen.send(Intent::DetailsLoaded(tool_id, result), cx);
                })
                .detach();
            }
            Effect::Probe => self.board.update(cx, NagBoard::retry_probe),
        }
    }

    /// Feeds the board's probe state and each new answer to the model.
    fn follow_probe(&mut self, cx: &mut Context<Self>) {
        let (probing, answers, error) = {
            let registry = self.board.read(cx).registry();
            (
                registry.is_probing(),
                registry.probe_answers(),
                registry.load_error().cloned(),
            )
        };
        if answers != self.seen_answers {
            self.seen_answers = answers;
            self.send(Intent::ProbeAnswered(error.map_or(Ok(()), Err)), cx);
        }
        if probing != self.seen_probing {
            self.seen_probing = probing;
            self.send(Intent::ProbeRunning(probing), cx);
        }
    }

    /// Places `text` on the clipboard and confirms with a toast.
    fn copy(screen: &Entity<Self>, text: &str, toast: &'static str, cx: &mut App) {
        let (clipboard, overlays) = {
            let screen = screen.read(cx);
            (screen.host.clipboard.clone(), screen.overlays.clone())
        };
        clipboard.write_text(text, cx);
        overlays.toast(ToastSpec::success(toast), cx);
    }

    /// Dismisses a tool's readiness reminder through the shell's board,
    /// which hides it at once on every surface and writes it (90 days).
    fn dismiss(screen: &Entity<Self>, tool_id: &str, cx: &mut App) {
        let board = screen.read(cx).board.clone();
        board.update(cx, |board, cx| {
            board.dismiss(NagId::Tool(tool_id.to_owned()), cx);
        });
    }

    /// Whether a tool's reminder is dismissed (its install command hides).
    fn dismissed(screen: &Entity<Self>, tool_id: &str, cx: &App) -> bool {
        screen
            .read(cx)
            .board
            .read(cx)
            .registry()
            .is_dismissed(&NagId::Tool(tool_id.to_owned()))
    }

    /// Opens an allow-listed docs link (a refusal shows a toast).
    fn open_docs(screen: &Entity<Self>, url: &str, cx: &mut App) {
        let (links, overlays) = {
            let screen = screen.read(cx);
            (screen.host.links.clone(), screen.overlays.clone())
        };
        open_link(links, &overlays, url, cx).detach();
    }
}

/// Whether a focused control is drawn in the page's scroller, so focusing
/// it scrolls it into view: the page's own controls, and the platform strip
/// and readiness banners drawn at its top.
pub fn scrolls_with_page(id: &str) -> bool {
    id.starts_with(FOCUS_PREFIX)
        || id.starts_with(crate::widgets::nags::NAG_PREFIX)
        || id.starts_with("platform.")
}

/// Builds the page and registers its controls with `focus`, in Tab order.
pub fn build(
    screen: &Entity<HostToolsScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let (scroll, board) = {
        let page = screen.read(cx);
        (page.scroll.clone(), page.board.clone())
    };
    // The platform strip and the readiness reminders come from the shell's
    // board, as on the Library and Launch surfaces (YAN-904).
    let platform = crate::widgets::platform_banner::platform(&board, &theme, focus, window, cx);
    let nags =
        crate::widgets::nags::stack(&board, Surface::HostTools, None, &theme, focus, window, cx);
    let body = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(20.0))
        .children(platform)
        .children(nags)
        .children(hero::refresh_alert(screen, &theme, focus, window, cx))
        .child(hero::build(screen, &theme, cx))
        .children(capabilities::build(screen, &theme, focus, window, cx))
        .child(inventory::build(screen, &theme, focus, window, cx));
    div()
        .id("host-tools.scroll")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .child(body)
        .into_any_element()
}
