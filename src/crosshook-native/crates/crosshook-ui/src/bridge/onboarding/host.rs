//! [`onboarding_host`]: the wizard's [`OnboardingHost`] over the bootstrapped app.

use std::rc::Rc;

use gpui::App;

use super::{AppOnboarding, OnboardingEffects};
use crate::bridge::{
    external_links, AppProfileEditor, PortalFileChooser, ProfileEditorEffects, Session,
};
use crate::platform::clipboard::SystemClipboard;
use crate::screens::onboarding::OnboardingHost;

/// The production host: the wizard's service effects through [`AppOnboarding`], the embedded
/// profile editor on [`ProfileEditorEffects::creating_runner`] (a wizard-created profile is saved
/// through `ProfileWriter::create`, which refuses a name a saved profile already has), the system
/// clipboard, the allow-listed
/// OpenURI links, and the Deck flag of the controller session.
///
/// `first_run` reads the startup report once, when the shell asks (`Session::startup_snapshot`,
/// recomputed from the settings and the profile list on every read); a failed read means "not
/// due", so onboarding never blocks the app.
pub fn onboarding_host(session: &Session, cx: &App) -> OnboardingHost {
    let editor_runner = ProfileEditorEffects::creating_runner(
        AppProfileEditor::new(session),
        Rc::new(PortalFileChooser::new(session, cx)),
    );
    let startup = session.clone();
    OnboardingHost {
        runner: Rc::new(OnboardingEffects::new(AppOnboarding::new(session))),
        editor_runner,
        clipboard: Rc::new(SystemClipboard),
        links: external_links(session),
        steam_deck: session.controller().steam_deck,
        first_run: Some(Rc::new(move || {
            let snapshot = startup.startup_snapshot();
            Box::pin(async move {
                match snapshot.await {
                    Ok(snapshot) => snapshot.onboarding.should_open(),
                    Err(error) => {
                        tracing::warn!(%error, "the startup report could not be read; onboarding stays closed");
                        false
                    }
                }
            })
        })),
    }
}
