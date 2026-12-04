//! A launch waits for the launch options' pending writes (M3-08): the launch
//! request is built from the saved profile, so an option edited just before
//! Launch Game or Launch Trainer must be on disk first.

use std::rc::Rc;

use crosshook_view_model::launch::LaunchAction;
use gpui::{App, Context};

use super::LaunchFlow;

/// Settles pending option writes, then calls its continuation with `true`
/// once every edit is on disk (`false` when a write failed or conflicts; the
/// sub-tabs' chip shows why, and nothing launches). The continuation may run
/// at once.
pub type BeforeLaunch = Rc<dyn Fn(Rc<dyn Fn(bool, &mut App)>, &mut App)>;

impl LaunchFlow {
    /// Settles pending option writes before every launch.
    pub fn set_before_launch(&mut self, before: BeforeLaunch) {
        self.before_launch = Some(before);
    }

    /// Hands `action` to the settle hook, which launches once the writes
    /// settle. `false` without a hook: launch now.
    pub(super) fn settle_before_launch(
        &mut self,
        action: LaunchAction,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(before) = self.before_launch.clone() else {
            return false;
        };
        // The launch belongs to this generation; a reset or a profile switch
        // while the writes settle drops it.
        let generation = self.launch_generation;
        let weak = cx.weak_entity();
        before(
            Rc::new(move |settled, cx| {
                if !settled {
                    return;
                }
                let weak = weak.clone();
                // Deferred: the settle can answer at once, inside this update.
                cx.defer(move |cx| {
                    weak.update(cx, |flow, cx| {
                        if flow.launch_generation == generation {
                            flow.launch_now(action, cx);
                        }
                    })
                    .ok();
                });
            }),
            cx,
        );
        true
    }
}
