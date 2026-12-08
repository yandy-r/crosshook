//! The Compatibility page's Proton tab runs the Proton Manager's effects: the same port, the
//! same supervised installs and the same verified catalog entries. This adapter only wraps each
//! answer for [`ProtonVersionsViewModel`].

use std::rc::Rc;

use crosshook_view_model::compatibility::proton::{ProtonVersionsIntent, ProtonVersionsViewModel};
use crosshook_view_model::proton_manager::{ProtonManagerEffect, ProtonManagerViewModel};

use super::super::call::LocalFuture;
use super::super::effects::EffectRunner;

/// Runs the Proton tab's effects with a Proton Manager runner.
pub struct ProtonVersionsEffects(pub Rc<dyn EffectRunner<ProtonManagerViewModel>>);

impl EffectRunner<ProtonVersionsViewModel> for ProtonVersionsEffects {
    fn run(&self, effect: ProtonManagerEffect) -> LocalFuture<Option<ProtonVersionsIntent>> {
        let answer = self.0.run(effect);
        Box::pin(async move { answer.await.map(ProtonVersionsIntent::Service) })
    }
}
