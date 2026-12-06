//! Mark Known-Good from the hero header (YAN-861): tags the active profile's
//! newest config revision through the bridge's `ProfileExchangePort`
//! (`ProfileWriter`, metadata only) and tells the shell, which shows the
//! toast. Disabled without the metadata store, with Classic's text. The flow
//! is the editor's: the shared `ProfileExchange` view-model. While the
//! Profiles tab shows the embedded editor, the header hands the action to its
//! workspace, which writes pending edits first and shares the bar's busy state.

use crosshook_view_model::profile::exchange::{
    ExchangeAction, ExchangeEffect, ExchangeIntent, ProfileExchange,
};
use crosshook_view_model::ViewModel as _;
use gpui::{App, Context, Entity};

use super::{HeroEvent, HeroScreen};
use crate::bridge::call;
use crate::screens::profiles::workspace::ProfileWorkspaceView;

impl HeroScreen {
    /// Why Mark Known-Good is disabled for the active profile; `None` when
    /// it can run. (The header hides it when [`Self::has_known_good`] is
    /// false.) Follows the embedded workspace while it handles the action.
    pub fn known_good_reason(&self, cx: &App) -> Option<&'static str> {
        if self.history_writing(cx) {
            return Some("Configuration history is saving.");
        }
        let has_profile = self.vm.active_profile().is_some();
        match self.delegated_exchange(cx) {
            Some(workspace) => workspace.read(cx).exchange().and_then(|model| {
                model.disabled_reason(ExchangeAction::MarkKnownGood, has_profile)
            }),
            None => self
                .exchange
                .disabled_reason(ExchangeAction::MarkKnownGood, has_profile),
        }
    }

    /// Whether the host supplied the known-good port.
    pub fn has_known_good(&self) -> bool {
        self.known_good.is_some()
    }

    /// The header button's label and busy flag: the embedded workspace's
    /// while it handles Mark Known-Good, otherwise the hero's own.
    pub fn known_good_state(&self, cx: &App) -> (&'static str, bool) {
        fn state<P: Clone>(model: &ProfileExchange<P>) -> (&'static str, bool) {
            (
                model.label(ExchangeAction::MarkKnownGood),
                model.busy().is_some(),
            )
        }
        self.delegated_exchange(cx)
            .and_then(|workspace| workspace.read(cx).exchange().map(state))
            .unwrap_or_else(|| state(&self.exchange))
    }

    /// The embedded workspace, when it runs Mark Known-Good for the header.
    fn delegated_exchange(&self, cx: &App) -> Option<Entity<ProfileWorkspaceView>> {
        self.profile_workspace()
            .filter(|workspace| workspace.read(cx).exchange().is_some())
            .cloned()
    }

    /// Marks the active profile's newest revision known-good.
    pub fn mark_known_good(&mut self, cx: &mut Context<Self>) {
        if self.history_writing(cx) {
            return;
        }
        if let Some(workspace) = self.delegated_exchange(cx) {
            // Wait out a running autosave first: the workspace refuses to act
            // while one is in flight, and a failed write keeps the draft
            // without tagging anything.
            let editor = workspace.read(cx).editor().clone();
            let weak = workspace.downgrade();
            editor.update(cx, |editor, cx| {
                editor.settle_then(cx, move |_, saved, cx| {
                    if !saved {
                        return;
                    }
                    cx.defer(move |cx| {
                        weak.update(cx, |workspace, cx| {
                            workspace.request_exchange(ExchangeAction::MarkKnownGood, cx);
                        })
                        .ok();
                    });
                });
            });
            return;
        }
        let profile = self.vm.active_profile().map(str::to_owned);
        self.exchange_send(
            ExchangeIntent::Start {
                action: ExchangeAction::MarkKnownGood,
                profile,
            },
            cx,
        );
    }

    fn exchange_send(&mut self, intent: ExchangeIntent, cx: &mut Context<Self>) {
        let effects = self.exchange.reduce(intent);
        cx.notify();
        for effect in effects {
            match effect {
                ExchangeEffect::MarkKnownGood { profile } => {
                    let Some(port) = &self.known_good else {
                        continue;
                    };
                    call(
                        cx,
                        port.mark_known_good(profile.clone()),
                        move |screen: &mut Self, result, cx| {
                            if result.is_ok() {
                                screen.reload_config_history(&profile, cx);
                            }
                            screen
                                .exchange_send(ExchangeIntent::Finished(result.map(|()| None)), cx);
                        },
                    )
                    .detach();
                }
                ExchangeEffect::Notify(notice) => cx.emit(HeroEvent::Notice(notice)),
                // The hero runs only Mark Known-Good.
                _ => {}
            }
        }
    }
}
