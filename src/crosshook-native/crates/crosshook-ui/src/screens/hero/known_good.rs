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
use gpui::Context;

use super::{HeroEvent, HeroScreen};
use crate::bridge::call;

impl HeroScreen {
    /// Why Mark Known-Good is disabled for the active profile; `None` when
    /// it can run. (The header hides it when [`Self::has_known_good`] is
    /// false.)
    pub fn known_good_reason(&self) -> Option<&'static str> {
        self.exchange.disabled_reason(
            ExchangeAction::MarkKnownGood,
            self.vm.active_profile().is_some(),
        )
    }

    /// Whether the host supplied the known-good port.
    pub fn has_known_good(&self) -> bool {
        self.known_good.is_some()
    }

    /// The exchange view-model (the button's label and busy state).
    pub fn exchange(&self) -> &ProfileExchange {
        &self.exchange
    }

    /// Marks the active profile's newest revision known-good.
    pub fn mark_known_good(&mut self, cx: &mut Context<Self>) {
        let workspace = self
            .profile_workspace()
            .filter(|workspace| workspace.read(cx).exchange().is_some())
            .cloned();
        if let Some(workspace) = workspace {
            workspace.update(cx, |workspace, cx| {
                workspace.request_exchange(ExchangeAction::MarkKnownGood, cx);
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
                        port.mark_known_good(profile),
                        |screen: &mut Self, result, cx| {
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
