//! Reuses the profile workspace lifecycle dialogs for a selected Library profile.

use std::rc::Rc;

use super::super::{self as bridge, Session};
use crate::screens::library::CrudFactory;
use crate::screens::profiles::workspace::ProfileWorkspaceView;

pub(super) fn factory(session: Session) -> CrudFactory {
    Rc::new(move |overlays, window, cx| {
        let runner = bridge::ProfileEditorEffects::runner(
            bridge::AppProfileEditor::new(&session),
            Rc::new(bridge::PortalFileChooser::new(&session, cx)),
        );
        gpui::AppContext::new(cx, |cx| {
            ProfileWorkspaceView::new(
                runner,
                bridge::AppProfileAutosave::new(&session),
                bridge::ProfileChanges::subscribe(&session),
                bridge::AppProfileActions::new(&session),
                Some(overlays),
                window,
                cx,
            )
        })
    })
}
