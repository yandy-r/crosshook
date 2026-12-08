//! The Proton Manager page (M3-05): provider picker, install roots, install
//! progress with cancel, the installed tools and the available catalog.
//!
//! Parity oracle: Classic `ProtonManagerPage.tsx`, `ProtonManagerPanel.tsx`
//! and `components/proton-manager/*`.
//!
//! State lives in [`ProtonManagerViewModel`]; this module draws it and turns
//! input into intents. Service calls run through the host's effect runner
//! (the bridge's `ProtonManagerEffects` in production). Each started install
//! runs one progress subscription, keyed by its `op_id` and dropped once the
//! install ends, so nothing polls.

mod available;
pub(crate) mod controls;
mod header;
mod installed;
pub mod migration_review;
mod migration_rows;
mod status;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_a11y;
#[cfg(test)]
mod tests_frame_budget;
#[cfg(test)]
mod tests_interaction;
pub mod uninstall_confirm;

use std::rc::Rc;

use crosshook_view_model::proton_manager::{
    ProtonManagerIntent, ProtonManagerViewModel, UninstallStage,
};
use crosshook_widgets::collapsible::Disclosure;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{ModalId, Overlays};
use crosshook_widgets::r#virtual::{Layout, VirtualListState};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, ScrollHandle, StatefulInteractiveElement as _, Styled as _, Task, Window,
};

use crate::bridge::{self, EffectRunner, Keyed, ProgressFeeds};
use crate::format::FormatLocale;

/// Prefix of every focus id on the page (the shell reveals them in the page's scroller).
pub const FOCUS_PREFIX: &str = "proton-manager.";
/// Height of an available-version row, in logical pixels.
pub const ROW_HEIGHT: f32 = 64.0;
/// Height of the available list's viewport, in logical pixels: the list is virtualized, so
/// hundreds of releases cost one screenful of rows.
pub const AVAILABLE_HEIGHT: f32 = 448.0;

/// What the page needs from outside the view.
#[derive(Clone)]
pub struct ProtonManagerHost {
    /// Runs the view-model's effects.
    pub runner: Rc<dyn EffectRunner<ProtonManagerViewModel>>,
    /// Where the runner parks the progress feed of each started install.
    pub feeds: ProgressFeeds,
}

/// The page's state: the view-model, the available list and the live progress subscriptions.
pub struct ProtonManagerScreen {
    vm: ProtonManagerViewModel,
    runner: Rc<dyn EffectRunner<ProtonManagerViewModel>>,
    feeds: ProgressFeeds,
    progress: Keyed<String, Task<()>>,
    available: VirtualListState,
    scroll: ScrollHandle,
    /// Read once: release dates follow the session locale.
    locale: FormatLocale,
    overlays: Overlays,
    /// The `seq` of the last uninstall plan whose confirm was opened.
    confirm_opened: u64,
    /// The open migration review modal.
    migration_modal: Option<ModalId>,
    /// The review's row scroller, for focus reveal.
    migration_scroll: ScrollHandle,
    /// Whether the review's "Needs Manual Review" group is open; collapsed each time the
    /// modal opens, as Classic mounts it (runtime-only).
    manual_review: Disclosure,
}

impl ProtonManagerScreen {
    /// Builds the screen and loads the defaults, providers, roots and installed tools.
    pub fn new(host: ProtonManagerHost, overlays: Overlays, cx: &mut Context<Self>) -> Self {
        let theme = Theme::global(cx).clone();
        let mut screen = Self {
            vm: ProtonManagerViewModel::default(),
            runner: host.runner,
            feeds: host.feeds,
            progress: Keyed::default(),
            available: VirtualListState::new(
                Layout::Rows {
                    height: theme.scaled(ROW_HEIGHT),
                },
                0,
            ),
            scroll: ScrollHandle::new(),
            locale: FormatLocale::from_environment(),
            overlays,
            confirm_opened: 0,
            migration_modal: None,
            migration_scroll: ScrollHandle::new(),
            manual_review: Disclosure::new(),
        };
        screen.send(ProtonManagerIntent::Mount, cx);
        screen
    }

    /// Reduces `intent` and runs its effects; after every reduce the progress subscriptions
    /// follow the installs that have not ended.
    pub fn send(&mut self, intent: ProtonManagerIntent, cx: &mut Context<Self>) {
        let runner = self.runner.clone();
        bridge::dispatch_observed(
            self,
            intent,
            |screen| &mut screen.vm,
            Self::observe,
            &runner,
            cx,
        );
    }

    /// The view-model, for tests.
    pub fn view_model(&self) -> &ProtonManagerViewModel {
        &self.vm
    }

    /// The page's scroller, for focus reveal.
    pub fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// Runs after every reduce: follows the installs and opens a fresh uninstall plan's confirm.
    fn observe(&mut self, cx: &mut Context<Self>) {
        self.sync_progress(cx);
        self.open_uninstall_confirm(cx);
        self.sync_migration_modal(cx);
    }

    /// Opens the confirm for a plan that has not been shown yet. Every way the dialog closes
    /// answers the view-model; only an armed Confirm answers yes.
    fn open_uninstall_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.vm.pending_uninstall() else {
            return;
        };
        let UninstallStage::Confirming(plan) = &pending.stage else {
            return;
        };
        if pending.seq == self.confirm_opened {
            return;
        }
        self.confirm_opened = pending.seq;
        let spec = uninstall_confirm::spec(&pending.tool, plan);
        let path = pending.tool.path.clone();
        let me = cx.entity().downgrade();
        let answer = {
            let (me, path) = (me.clone(), path.clone());
            move |confirmed: bool, cx: &mut App| {
                me.update(cx, |screen, cx| {
                    let path = path.clone();
                    screen.send(
                        ProtonManagerIntent::UninstallAnswered { path, confirmed },
                        cx,
                    );
                })
                .ok();
            }
        };
        let opened = self
            .overlays
            .confirm_then(spec, cx, move |confirmed, _, cx| answer(confirmed, cx));
        if opened.is_none() {
            // The overlay stack is full: nothing was shown, so nothing is confirmed.
            cx.defer(move |cx| {
                me.update(cx, |screen, cx| {
                    let answer = ProtonManagerIntent::UninstallAnswered {
                        path,
                        confirmed: false,
                    };
                    screen.send(answer, cx);
                })
                .ok();
            });
        }
    }

    /// Starts a subscription for each new install and drops the ones that ended.
    fn sync_progress(&mut self, cx: &mut Context<Self>) {
        let live: Vec<String> = self.vm.live_ops().map(str::to_owned).collect();
        let feeds = self.feeds.clone();
        self.progress.sync(live, |op_id| {
            let feed = feeds.take(op_id)?;
            let (op, ended) = (op_id.clone(), op_id.clone());
            Some(bridge::progress_subscription(
                cx,
                feed,
                move |screen: &mut Self, progress, cx| {
                    let op_id = op.clone();
                    screen.send(ProtonManagerIntent::Progress { op_id, progress }, cx);
                },
                move |screen, cx| screen.send(ProtonManagerIntent::ProgressEnded(ended), cx),
            ))
        });
    }
}

/// Builds the page and registers its controls with `focus`, in Tab order. The shell places it
/// under the route banner.
pub fn build(
    screen: &Entity<ProtonManagerScreen>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::global(cx).clone();
    let scroll = screen.read(cx).scroll.clone();
    let header = header::build(screen, &theme, focus, window, cx);
    let status = status::build(screen, &theme, focus, window, cx);
    let installed = installed::build(screen, &theme, focus, window, cx);
    let available = available::build(screen, &theme, focus, window, cx);
    div()
        .id("proton-manager.scroll")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(20.0))
                .child(header)
                .children(status)
                .child(installed)
                .child(available),
        )
        .into_any_element()
}
