//! The Proton tab (Classic `ProtonVersionsPanel`): its own entity, built with the page and loaded
//! the first time the tab shows, so a visit that stays on Trainer reports never reads the
//! catalog.
//!
//! State lives in [`ProtonVersionsViewModel`]; every effect runs through the Proton Manager's
//! runner (the bridge's `ProtonManagerEffects` in production), so installs are the same
//! supervised, owner-scoped `protonup-install` jobs into a backend-resolved root. Each started
//! install runs one progress subscription keyed by its `op_id`, dropped once it ends: nothing
//! polls.

mod available;
mod installed;
mod view;

#[cfg(all(test, feature = "test-support"))]
mod tests;

use std::rc::Rc;

use crosshook_view_model::compatibility::proton::{ProtonVersionsIntent, ProtonVersionsViewModel};
use crosshook_view_model::proton_manager::ProtonManagerIntent;
use crosshook_widgets::r#virtual::{Layout, VirtualListState};
use crosshook_widgets::theme::Theme;
use gpui::{Context, Task};

use crate::bridge::{self, Keyed, ProgressFeeds, ProtonVersionsEffects};
use crate::screens::proton_manager::{ProtonManagerHost, ROW_HEIGHT};

pub(super) use view::panel;

/// The Proton tab's state: the view-model, the release list and the live progress
/// subscriptions. The three sections' open states are runtime-only.
pub struct ProtonVersionsPanel {
    vm: ProtonVersionsViewModel,
    runner: Rc<ProtonVersionsEffects>,
    feeds: ProgressFeeds,
    progress: Keyed<String, Task<()>>,
    versions: VirtualListState,
    catalog_open: bool,
    available_open: bool,
    installed_open: bool,
}

impl ProtonVersionsPanel {
    /// The panel over the Proton Manager's runner; nothing is read until [`Self::show`].
    pub fn new(host: ProtonManagerHost, cx: &mut Context<Self>) -> Self {
        let theme = Theme::global(cx).clone();
        Self {
            vm: ProtonVersionsViewModel::default(),
            runner: Rc::new(ProtonVersionsEffects(host.runner)),
            feeds: host.feeds,
            progress: Keyed::default(),
            versions: VirtualListState::new(
                Layout::Rows {
                    height: theme.scaled(ROW_HEIGHT),
                },
                0,
            ),
            catalog_open: true,
            available_open: true,
            installed_open: true,
        }
    }

    /// The tab is showing: the first time, load everything (later calls do nothing).
    pub fn show(&mut self, cx: &mut Context<Self>) {
        if !self.vm.mounted() {
            self.send(ProtonVersionsIntent::Mount, cx);
        }
    }

    /// The view-model, for tests.
    pub fn view_model(&self) -> &ProtonVersionsViewModel {
        &self.vm
    }

    /// Reduces `intent` and runs its effects; the progress subscriptions then follow the
    /// installs that have not ended.
    pub fn send(&mut self, intent: ProtonVersionsIntent, cx: &mut Context<Self>) {
        let runner = self.runner.clone();
        bridge::dispatch_observed(
            self,
            intent,
            |panel| &mut panel.vm,
            Self::sync_progress,
            &runner,
            cx,
        );
    }

    /// Starts a subscription for each new install and drops the ones that ended.
    fn sync_progress(&mut self, cx: &mut Context<Self>) {
        let live: Vec<String> = self.vm.manager().live_ops().map(str::to_owned).collect();
        let feeds = self.feeds.clone();
        self.progress.sync(live, |op_id| {
            let feed = feeds.take(op_id)?;
            let (op, ended) = (op_id.clone(), op_id.clone());
            Some(bridge::progress_subscription(
                cx,
                feed,
                move |panel: &mut Self, progress, cx| {
                    let op_id = op.clone();
                    let intent = ProtonManagerIntent::Progress { op_id, progress };
                    panel.send(ProtonVersionsIntent::Service(intent), cx);
                },
                move |panel, cx| {
                    let intent = ProtonManagerIntent::ProgressEnded(ended);
                    panel.send(ProtonVersionsIntent::Service(intent), cx);
                },
            ))
        });
    }
}
