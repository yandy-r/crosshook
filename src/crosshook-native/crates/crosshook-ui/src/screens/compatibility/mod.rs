//! The Compatibility page (YAN-776): the hub header and its two tabs, the community Trainer
//! reports and the Proton versions.
//!
//! Parity oracle: Classic `CompatibilityPage.tsx`, `CompatibilityViewer.tsx` and
//! `ProtonVersionsPanel.tsx`. State lives in
//! [`CompatibilityViewModel`]; this module draws it and turns input into intents. The reports are
//! read through the bridge's [`ReportsPort`] on mount, on every route entry and on a lagged app
//! bus (`UiEvent::Resync`); there is no polling. A filter change never filters on the keystroke:
//! the view-model returns [`Effect::Filter`] and the pass runs on gpui's background executor over
//! a snapshot (see [`CompatibilityScreen::send`]). Untrusted tap text goes through
//! `crosshook_widgets::text::one_line`. Every tab keeps its state while the other one shows
//! (runtime-only). The Proton tab is its own entity ([`proton::ProtonVersionsPanel`]), loaded
//! the first time it shows.

mod header;
pub mod proton;
mod trainer;

#[cfg(all(test, feature = "test-support"))]
mod tests;

use std::rc::Rc;
use std::sync::Arc;

use crosshook_view_model::compatibility::{CompatibilityViewModel, Effect, Intent, Options, Tab};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Suggestions, TextInputState};
use crosshook_widgets::r#virtual::{Layout, VirtualListState};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, AppContext as _, Context, Entity, IntoElement as _, ParentElement as _,
    SharedString, Styled as _, Task, Window,
};

use crate::bridge::community::ReportsPort;
use crate::bridge::{self, Session, UiEvent};
use crate::screens::proton_manager::ProtonManagerHost;
use proton::ProtonVersionsPanel;

/// Prefix of every focus id on the page.
pub const FOCUS_PREFIX: &str = "compatibility.";
/// Focus id of the first tab: the route's default focus.
pub const DEFAULT_FOCUS: &str = "compatibility.tab.0";

/// What the page needs from outside the view.
#[derive(Clone)]
pub struct CompatibilityHost {
    /// Reads the Trainer reports.
    pub reports: Rc<dyn ReportsPort>,
    /// The app event bus, for a lagged-bus refetch. `None` (tests of the page alone) skips it.
    pub events: Option<Session>,
    /// The Proton tab's link to the Proton services (the Proton Manager's runner). `None` (tests
    /// of the Trainer tab alone) draws a line naming the Proton Manager instead.
    pub proton: Option<ProtonManagerHost>,
}

/// One of the three Trainer filter fields: its text input and its suggestions.
struct FilterField {
    input: Entity<TextInputState>,
    suggestions: Suggestions,
}

impl FilterField {
    fn new(window: &mut Window, cx: &mut Context<CompatibilityScreen>) -> Self {
        Self {
            input: cx.new(|cx| TextInputState::new(window, cx)),
            suggestions: Suggestions::new(window, cx),
        }
    }
}

/// The page's state.
pub struct CompatibilityScreen {
    model: CompatibilityViewModel,
    port: Rc<dyn ReportsPort>,
    /// The result cards. Replaced whenever the shown reports change, which scrolls to the top.
    rows: VirtualListState,
    /// Game, trainer and platform.
    filters: [FilterField; 3],
    /// Classic's "Filters" and "Results" sections start open; the user's toggles win.
    filters_open: bool,
    results_open: bool,
    /// Whether the route is showing: only then does a lagged app bus read the reports again
    /// (entering the route reads them anyway).
    active: bool,
    /// The newest background filter pass; replacing it drops the older delivery.
    filter_task: Option<Task<()>>,
    /// The newest suggestion conversion.
    suggest_task: Option<Task<()>>,
    /// The Proton tab, when the host links it.
    proton: Option<Entity<ProtonVersionsPanel>>,
    _events: Option<Task<()>>,
}

impl CompatibilityScreen {
    /// Builds the page, subscribes to the app events and reads the reports.
    pub fn new(host: CompatibilityHost, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // First, so it is subscribed before the read is requested.
        let events = host.events.map(|session| {
            bridge::app_events(&session, cx, |screen: &mut Self, event, cx| {
                if event == UiEvent::Resync && screen.active {
                    screen.send(Intent::Resync, cx);
                    screen.reload_proton(cx);
                }
            })
        });
        let mut screen = Self {
            model: CompatibilityViewModel::default(),
            port: host.reports,
            rows: Self::rows(0),
            filters: [
                FilterField::new(window, cx),
                FilterField::new(window, cx),
                FilterField::new(window, cx),
            ],
            filters_open: true,
            results_open: true,
            active: true,
            filter_task: None,
            suggest_task: None,
            proton: host
                .proton
                .map(|proton| cx.new(|cx| ProtonVersionsPanel::new(proton, cx))),
            _events: events,
        };
        screen.load(cx);
        screen
    }

    /// Reads the reports again (entering the route).
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.send(Intent::Load, cx);
    }

    /// The route is entered (reads the reports again) or left (a lagged app bus is ignored).
    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.active = active;
        if active {
            self.load(cx);
            self.reload_proton(cx);
        }
    }

    /// Reads the Proton tab's installs, roots and catalog again, once it has been shown (an
    /// install or uninstall on the Proton Manager page shows up here).
    fn reload_proton(&mut self, cx: &mut Context<Self>) {
        if let Some(proton) = &self.proton {
            proton.update(cx, |panel, cx| {
                panel.send(
                    crosshook_view_model::compatibility::proton::ProtonVersionsIntent::Reload,
                    cx,
                );
            });
        }
    }

    fn rows(count: usize) -> VirtualListState {
        VirtualListState::new(Layout::Measured, count)
    }

    fn send(&mut self, intent: Intent, cx: &mut Context<Self>) {
        bridge::stall::time_update("Compatibility", || {
            let (shown, loaded) = (self.model.shown_version(), self.model.loaded_version());
            for effect in self.model.reduce(intent) {
                self.run(effect, cx);
            }
            if self.model.tab() == Tab::Proton {
                if let Some(proton) = &self.proton {
                    proton.update(cx, ProtonVersionsPanel::show);
                }
            }
            // A new list (and its scroll position) only when the cards actually changed.
            if self.model.shown_version() != shown {
                self.rows = Self::rows(self.model.shown().len());
            }
            if self.model.loaded_version() != loaded {
                self.suggest(self.model.options().clone(), cx);
            }
            cx.notify();
        });
    }

    fn run(&mut self, effect: Effect, cx: &mut Context<Self>) {
        match effect {
            Effect::FetchReports => {
                let work = self.port.reports();
                bridge::call(cx, work, |screen, result, cx| {
                    screen.send(Intent::Loaded(result), cx);
                })
                .detach();
            }
            Effect::Filter {
                generation,
                query,
                index,
            } => {
                let pass = cx.background_spawn(async move { index.filter(&query) });
                self.filter_task = Some(bridge::call(cx, pass, move |screen, indices, cx| {
                    screen.send(
                        Intent::Filtered {
                            generation,
                            indices,
                        },
                        cx,
                    );
                }));
            }
        }
    }

    /// Offers the new reports' values in the three fields. The strings are converted on a
    /// worker; replacing the task drops an older conversion.
    fn suggest(&mut self, options: Arc<Options>, cx: &mut Context<Self>) {
        let work = cx.background_spawn(async move {
            [&options.games, &options.trainers, &options.platforms].map(|values| {
                values
                    .iter()
                    .map(|value| SharedString::from(value.as_str()))
                    .collect::<Vec<_>>()
            })
        });
        self.suggest_task = Some(bridge::call(cx, work, |screen, lists, cx| {
            for (field, list) in screen.filters.iter().zip(lists) {
                field.suggestions.set(list, cx);
            }
        }));
    }
}

/// Draws the page and registers its controls in the content focus zone.
pub fn build(
    screen: &Entity<CompatibilityScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let (tab, status, proton) = {
        let view = screen.read(cx);
        (
            view.model.tab(),
            view.model.trainer_status(),
            view.proton.clone(),
        )
    };
    // Registered in tree order: the tabs, then the active panel's controls.
    let tabs = header::tabs(screen, focus, window, cx);
    let body = match tab {
        Tab::Trainer => trainer::viewer(screen, &theme, focus, window, cx),
        Tab::Proton => match &proton {
            Some(panel) => proton::panel(panel, &theme, focus, window, cx),
            None => bridge_missing(&theme, cx),
        },
    };
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(header::hub(&theme, tab, &status, cx))
        .child(header::workspace(&theme, tabs, body))
        .into_any_element()
}

/// The Proton tab without a Proton service link (tests of the Trainer tab alone).
fn bridge_missing(theme: &Theme, cx: &App) -> AnyElement {
    crosshook_widgets::parts::status_line(
        theme,
        "compatibility.proton.unlinked",
        "Install and manage Proton versions in the Proton Manager.",
        cx,
    )
}
