//! [`library_host`]: the Library page's [`LibraryHost`] over the bootstrapped app.

use std::rc::Rc;

use crate::screens::library::{AutoLoadFn, LibraryHost, LibraryScreen};

use super::{crud, selection, AppLibrary, AppSteamImport, LibraryEffects};
use crate::bridge::{app_events, AppCollections, AppCoverArt, Session};

/// The production host: effects through [`AppLibrary`], app events through one bus
/// subscription, covers through [`AppCoverArt`], Import from Steam through [`AppSteamImport`].
/// `open_detail` and `add_game`
/// are `None` here: the shell fills them (Hero Detail when it is given a hero host, the
/// onboarding wizard when it is given an onboarding host).
pub fn library_host(session: &Session) -> LibraryHost {
    let port = AppLibrary::new(session.clone());
    let favorites_available = port.favorites_available();
    let events = session.clone();
    LibraryHost {
        runner: LibraryEffects::runner(port),
        events: Rc::new(move |cx| {
            app_events(&events, cx, |screen: &mut LibraryScreen, event, cx| {
                screen.on_app_event(event, cx);
            })
        }),
        covers: Rc::new(AppCoverArt::new(session.clone())),
        favorites_available,
        open_detail: None,
        add_game: None,
        crud: Some(crud::factory(session.clone())),
        selection: Some(Rc::new(selection::SelectionEffects(session.clone()))),
        collections: Some(Rc::new(AppCollections::new(session))),
        auto_load: Some(auto_load(session)),
        steam_import: Some(Rc::new(AppSteamImport::new(session.clone()))),
    }
}

/// Reads the startup report's auto-load profile (recomputed from the settings and the profile
/// list on each read). A failed read selects nothing, so it never blocks the Library.
fn auto_load(session: &Session) -> AutoLoadFn {
    let session = session.clone();
    Rc::new(move || {
        let snapshot = session.startup_snapshot();
        Box::pin(async move {
            match snapshot.await {
                Ok(snapshot) => snapshot.auto_load_profile,
                Err(error) => {
                    tracing::warn!(%error, "the startup report could not be read; no profile is auto-loaded");
                    None
                }
            }
        })
    })
}
