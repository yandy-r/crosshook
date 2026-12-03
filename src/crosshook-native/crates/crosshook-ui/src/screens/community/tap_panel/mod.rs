use std::rc::Rc;

use crosshook_view_model::community::taps::{Effect, Intent, SyncResult, Tap, TapModel};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::form::TextInputState;
use gpui::{AppContext as _, Context, Entity, EventEmitter, Task, Window};

use crate::bridge::community::{StartedSync, TapPort};
use crate::bridge::{self, Keyed};

mod view;

pub use view::build_taps;

/// The containing screen can refresh its indexed rows when taps change.
pub struct TapPanelEvent;

/// Tap form, subscriptions and an event-driven sync subscription.
pub struct TapPanel {
    port: Rc<dyn TapPort>,
    model: TapModel,
    url: String,
    branch: String,
    url_input: Entity<TextInputState>,
    branch_input: Entity<TextInputState>,
    sync: Option<(String, Rc<dyn Fn()>)>,
    feeds: Keyed<String, Task<()>>,
}

impl EventEmitter<TapPanelEvent> for TapPanel {}

impl TapPanel {
    /// Mount the tap panel and load settings asynchronously.
    pub fn new(port: Rc<dyn TapPort>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut panel = Self {
            port,
            model: TapModel::default(),
            url: String::new(),
            branch: String::new(),
            url_input: cx.new(|cx| TextInputState::new(window, cx)),
            branch_input: cx.new(|cx| TextInputState::new(window, cx)),
            sync: None,
            feeds: Keyed::default(),
        };
        panel.load(cx);
        panel
    }

    /// Re-read subscriptions and Offline Mode when Browse is entered.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.send(Intent::Load, cx);
    }

    pub(super) fn cached_sync(&self) -> Option<bool> {
        match &self.model.last_sync {
            Some(SyncResult::Complete(cached)) => Some(!cached.is_empty()),
            Some(SyncResult::Cancelled) | None => None,
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        self.send(
            Intent::Add(Tap {
                url: self.url.clone(),
                branch: (!self.branch.is_empty()).then(|| self.branch.clone()),
                pinned_commit: None,
            }),
            cx,
        );
    }

    fn send(&mut self, intent: Intent, cx: &mut Context<Self>) {
        bridge::stall::time_update("Community taps", || self.reduce(intent, cx));
    }

    fn reduce(&mut self, intent: Intent, cx: &mut Context<Self>) {
        for effect in self.model.reduce(intent) {
            match effect {
                Effect::Load => bridge::call(cx, self.port.load(), |panel, result, cx| {
                    panel.send(Intent::Loaded(result), cx);
                })
                .detach(),
                Effect::Add(tap) => bridge::call(cx, self.port.add(tap), |panel, result, cx| {
                    if result.is_ok() {
                        panel.url.clear();
                        panel.branch.clear();
                    }
                    panel.send(Intent::Updated(result), cx);
                })
                .detach(),
                Effect::Remove(tap) => {
                    bridge::call(cx, self.port.remove(tap), |panel, result, cx| {
                        panel.send(Intent::Updated(result), cx);
                    })
                    .detach();
                }
                Effect::Sync => {
                    bridge::call(cx, self.port.sync(), |panel, result, cx| match result {
                        Ok(started) => panel.subscribe(started, cx),
                        Err(error) => panel.send(Intent::SyncFinished(Err(error)), cx),
                    })
                    .detach();
                }
                Effect::Cancel => {
                    if let Some((_, cancel)) = &self.sync {
                        cancel();
                    }
                }
                Effect::RefreshCatalog => cx.emit(TapPanelEvent),
            }
        }
        cx.notify();
    }

    fn subscribe(&mut self, StartedSync { id, cancel, feed }: StartedSync, cx: &mut Context<Self>) {
        self.sync = Some((id.clone(), cancel));
        self.feeds.ensure(id, || {
            bridge::job_subscription(cx, feed, |panel, intent, cx| {
                if matches!(intent, Intent::SyncFinished(_)) {
                    if let Some((id, _)) = panel.sync.take() {
                        panel.feeds.remove(&id);
                    }
                }
                panel.send(intent, cx);
            })
        });
        self.send(Intent::SyncStarted, cx);
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;
