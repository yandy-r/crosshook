//! [`library_host`]: the Library page's [`LibraryHost`] over the bootstrapped app.

use std::rc::Rc;

use crate::screens::library::{LibraryHost, LibraryScreen};

use super::{crud, selection, AppLibrary, LibraryEffects};
use crate::bridge::{app_events, AppCollections, AppCoverArt, Session};

/// The production host: effects through [`AppLibrary`], app events through one bus
/// subscription, covers through [`AppCoverArt`]. `open_detail` and `add_game`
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
    }
}
