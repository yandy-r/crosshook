//! The Classic handoff waits for pending writes: the launch options sub-tabs
//! first, then the Trainer tab. Quitting the native UI must not cancel a save
//! in flight or drop a retained draft.

use std::rc::Rc;

use crosshook_view_model::hero::{HeroIntent, HeroTab};
use gpui::Context;

use super::{HeroEvent, HeroScreen};

impl HeroScreen {
    /// Emits [`HeroEvent::OpenInClassic`] once every pending write commits.
    /// A failed or conflicting write cancels the handoff: the native UI stays
    /// open on the tab that holds Retry and the conflict controls. With
    /// nothing pending the event goes out directly.
    pub(super) fn hand_off_when_settled(
        &mut self,
        tab: HeroTab,
        profile: String,
        cx: &mut Context<Self>,
    ) {
        // Settles even when nothing looks unsaved: an Environment edit typed
        // but not yet blurred is written by the settle's flush.
        let Some(options) = self.launch_options.clone() else {
            self.hand_off_after_trainer(tab, profile, cx);
            return;
        };
        let weak = cx.weak_entity();
        options.update(cx, |options, cx| {
            options.settle_then(
                Rc::new(move |settled, cx| {
                    let (profile, weak) = (profile.clone(), weak.clone());
                    // Deferred: with nothing pending this runs at once, while
                    // the hero is still being updated.
                    cx.defer(move |cx| {
                        weak.update(cx, move |screen, cx| {
                            if settled {
                                screen.hand_off_after_trainer(tab, profile, cx);
                            } else {
                                screen.send(HeroIntent::SelectTab(HeroTab::LaunchOptions), cx);
                            }
                        })
                        .ok();
                    });
                }),
                cx,
            );
        });
    }

    fn hand_off_after_trainer(&mut self, tab: HeroTab, profile: String, cx: &mut Context<Self>) {
        if !self.trainer.read(cx).has_unsaved() {
            cx.emit(HeroEvent::OpenInClassic { tab, profile });
            return;
        }
        let weak = cx.weak_entity();
        self.trainer.update(cx, |trainer, cx| {
            trainer.settle_then(
                Rc::new(move |settled, cx| {
                    let (profile, weak) = (profile.clone(), weak.clone());
                    // Deferred: a settled or failed write can answer at once,
                    // while the hero is still being updated.
                    cx.defer(move |cx| {
                        weak.update(cx, move |screen, cx| {
                            if settled {
                                cx.emit(HeroEvent::OpenInClassic { tab, profile });
                            } else {
                                screen.send(HeroIntent::SelectTab(HeroTab::Trainer), cx);
                            }
                        })
                        .ok();
                    });
                }),
                cx,
            );
        });
    }
}
