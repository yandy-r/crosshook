//! [`library_host`]: the Library page's [`LibraryHost`] over the bootstrapped app.

use std::rc::Rc;

use crate::screens::library::{LibraryHost, LibraryScreen};

use super::{library_intents, AppLibrary, LibraryEffects};
use crate::bridge::{app_events, AppCoverArt, Session};

/// The production host: effects through [`AppLibrary`], app events through one bus
/// subscription mapped by [`library_intents`], covers through [`AppCoverArt`]. Hero Detail is
/// not ported yet (M2-03), so `open_detail` is `None`.
pub fn library_host(session: &Session) -> LibraryHost {
    let port = AppLibrary::new(session.clone());
    let favorites_available = port.favorites_available();
    let events = session.clone();
    LibraryHost {
        runner: LibraryEffects::runner(port),
        events: Rc::new(move |cx| {
            app_events(&events, cx, |screen: &mut LibraryScreen, event, cx| {
                for intent in library_intents(event) {
                    screen.send(intent, cx);
                }
            })
        }),
        covers: Rc::new(AppCoverArt::new(session.clone())),
        favorites_available,
        open_detail: None,
    }
}
