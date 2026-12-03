//! The shell's one nag board (YAN-904, M3-12): the view-model that decides
//! which readiness nags and platform banners are active, its effects and
//! the app-event subscription, in one place.
//!
//! The board is not a view: pages render from [`NagBoard::registry`] and
//! report user actions through [`NagBoard::dismiss`],
//! [`NagBoard::reset`] and [`NagBoard::refresh_platform`]. Dismissals are
//! optimistic: the nag hides in the reduce that asks for the dismissal and
//! comes back, with the error, when the write fails.
//!
//! # Errors
//!
//! A failed dismissal or reset write is raised once as an error toast
//! ("Tip not dismissed" / "Tips not restored") and then dropped from the
//! registry, so one failure is shown once. A failed probe is **not**
//! toasted: a probe that fails at every start must not nag at every start.
//! It stays readable through [`NagBoard::registry`]
//! (`NagRegistry::load_error`) for the pages that show the platform status.
//!
//! Order on mount: the app-event subscription starts first (it subscribes
//! before returning), then the first probe is requested, so no event falls
//! between the two. Every subscription is event-driven; nothing polls.

use std::rc::Rc;

use crosshook_view_model::nags::{Intent, NagId, NagRegistry};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::overlay::{Overlays, ToastSpec};
use gpui::{Context, Task};

use crate::bridge::{self, NagsEffects, NagsPort, Session};
use crate::platform::links::ExternalLinks;

/// A scripted port for the tests of every surface that renders from the board.
#[cfg(all(test, feature = "test-support"))]
pub(crate) mod fake;

/// Fixed toast title when a dismissal could not be persisted.
const DISMISS_FAILED: &str = "Tip not dismissed";
/// Fixed toast title when the dismissed tips could not be restored.
const RESET_FAILED: &str = "Tips not restored";

/// What the board needs from outside the view.
#[derive(Clone)]
pub struct NagBoardHost {
    /// Runs the registry's effects.
    pub port: Rc<dyn NagsPort>,
    /// The app to subscribe to for resyncs and background-protection
    /// changes; `None` for a board driven by hand (tests).
    pub events: Option<Session>,
    /// Opens a banner's documentation link through the allow-listed portal
    /// path; `None` hides every Open documentation button (tests of the
    /// shell alone).
    pub links: Option<Rc<dyn ExternalLinks>>,
}

/// The shell's one nag registry: runs the view-model, its effects and the
/// app-event subscription, and raises the error toasts.
pub struct NagBoard {
    registry: NagRegistry,
    runner: Rc<NagsEffects>,
    overlays: Overlays,
    links: Option<Rc<dyn ExternalLinks>>,
    /// Kept so the subscription lives as long as the board; dropping it
    /// unsubscribes.
    _events: Option<Task<()>>,
}

impl NagBoard {
    /// Builds the board: subscribes to the app events, then requests the
    /// first probe.
    pub fn new(host: NagBoardHost, overlays: Overlays, cx: &mut Context<Self>) -> Self {
        let runner = Rc::new(NagsEffects::new(host.port));
        // First, so it is subscribed before the probe is requested.
        let events = host.events.map(|session| {
            bridge::app_events(&session, cx, |board: &mut Self, event, cx| {
                if let Some(intent) = bridge::nag_intent(&event) {
                    board.send(intent, cx);
                }
            })
        });
        let mut board = Self {
            registry: NagRegistry::default(),
            runner,
            overlays,
            links: host.links,
            _events: events,
        };
        board.send(Intent::Reload, cx);
        board
    }

    /// The view-model, for pages that render nags and banners.
    pub fn registry(&self) -> &NagRegistry {
        &self.registry
    }

    /// The window's overlay host, for the banners' own notices (a copied
    /// install command).
    pub fn overlays(&self) -> &Overlays {
        &self.overlays
    }

    /// The link backend of the banners' Open documentation buttons, when
    /// the host gave one.
    pub fn links(&self) -> Option<&Rc<dyn ExternalLinks>> {
        self.links.as_ref()
    }

    /// Reduces `intent` and runs the effects it returns, answering each one
    /// back into the registry. Runs after every reduce:
    /// [`after_reduce`](Self::after_reduce).
    pub fn send(&mut self, intent: Intent, cx: &mut Context<Self>) {
        let runner = self.runner.clone();
        bridge::dispatch_observed(
            self,
            intent,
            |board| &mut board.registry,
            Self::after_reduce,
            &runner,
            cx,
        );
    }

    /// Dismisses a nag; it hides at once and the service writes in the
    /// background.
    pub fn dismiss(&mut self, id: NagId, cx: &mut Context<Self>) {
        self.send(Intent::Dismiss(id), cx);
    }

    /// Restores every dismissed tip.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.send(Intent::ResetDismissals, cx);
    }

    /// Runs the readiness probe again (Settings' "Check again" after a
    /// reset whose probe failed).
    pub fn retry_probe(&mut self, cx: &mut Context<Self>) {
        self.send(Intent::Reload, cx);
    }

    /// Re-reads the gamescope session flag and the background-protection
    /// state without probing.
    pub fn refresh_platform(&mut self, cx: &mut Context<Self>) {
        self.send(Intent::RefreshPlatform, cx);
    }

    /// Runs after every reduce: shows a failed write once, then drops the
    /// reported errors. A failed probe is left for `load_error` to report.
    fn after_reduce(&mut self, cx: &mut Context<Self>) {
        let mut shown = false;
        if let Some((_, error)) = self.registry.dismiss_error() {
            self.overlays.toast(
                ToastSpec::error(DISMISS_FAILED).body(error.message.clone()),
                cx,
            );
            shown = true;
        }
        if let Some(error) = self.registry.reset_error() {
            self.overlays.toast(
                ToastSpec::error(RESET_FAILED).body(error.message.clone()),
                cx,
            );
            shown = true;
        }
        if shown {
            // Shown once; the registry has nothing to run for it.
            self.registry.reduce(Intent::ClearErrors);
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
