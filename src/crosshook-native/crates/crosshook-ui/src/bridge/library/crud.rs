//! Builds the profile workspaces the Library hosts: the Hero Profiles tab's editor
//! with its full actions bar, and the unmounted one behind the context menu's
//! rename, duplicate and delete. Both get the exchange actions; attaching them
//! only builds the port, so the context menu's copy costs nothing it uses.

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
        let exchange = bridge::AppProfileExchange::new(&session);
        let dialogs = bridge::file_dialogs(&session);
        let launchers = bridge::AppLauncherExport::new(&session);
        gpui::AppContext::new(cx, |cx| {
            let mut view = ProfileWorkspaceView::new(
                runner,
                bridge::AppProfileAutosave::new(&session),
                bridge::ProfileChanges::subscribe(&session),
                bridge::AppProfileActions::new(&session),
                Some(overlays),
                window,
                cx,
            );
            view.attach_exchange(exchange, dialogs.clone(), cx);
            view.attach_history(bridge::profile_history::AppProfileHistory(session.clone()));
            view.attach_launcher_export(
                Rc::new(launchers),
                Rc::new(crate::platform::clipboard::SystemClipboard),
                dialogs,
                window,
                cx,
            );
            view
        })
    })
}
