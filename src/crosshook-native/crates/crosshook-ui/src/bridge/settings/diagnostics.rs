//! Diagnostic Export effects: the bundle export on the app runtime
//! ([`crate::bridge::export_diagnostics`]), plus the production "Open
//! folder" (OpenURI portal `OpenDirectory`) and clipboard the Settings
//! screen uses after an export. The save dialog, Open folder and Copy path
//! need gpui, so the runner declines those effects (`None`) and the screen
//! runs them through its [`DiagnosticsHost`].

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use crosshook_view_model::settings::diagnostics::{
    DiagnosticsEffect, DiagnosticsIntent, DiagnosticsModel, ExportDone,
};

use super::super::call::LocalFuture;
use super::super::effects::EffectRunner;
use super::super::portal_parent::parent_for_active_window;
use super::super::portals::AshpdPortals;
use super::super::profile_exchange::open_folder_with;
use super::super::session::run_on;
use super::super::Session;
use crate::platform::clipboard::SystemClipboard;
use crate::platform::links::LinkOpenError;
use crate::screens::settings::DiagnosticsHost;

/// The production runner of [`DiagnosticsModel`] effects.
pub(super) struct DiagnosticsEffects {
    session: Session,
}

impl EffectRunner<DiagnosticsModel> for DiagnosticsEffects {
    fn run(&self, effect: DiagnosticsEffect) -> LocalFuture<Option<DiagnosticsIntent>> {
        match effect {
            DiagnosticsEffect::Export {
                path,
                replace,
                redact_paths,
            } => {
                let work =
                    super::super::export_diagnostics(&self.session, redact_paths, path, replace);
                Box::pin(async move {
                    let result = work.await.map(|bundle| ExportDone {
                        path: bundle.path,
                        display: bundle.display,
                        summary: bundle.summary,
                    });
                    Some(DiagnosticsIntent::Exported(result))
                })
            }
            // Screen-side effects (gpui): see the module docs.
            DiagnosticsEffect::ChooseDestination { .. }
            | DiagnosticsEffect::OpenFolder(_)
            | DiagnosticsEffect::CopyPath(_) => Box::pin(async { None }),
        }
    }
}

/// The production [`DiagnosticsHost`] over `session`.
pub fn diagnostics_host(session: &Session) -> DiagnosticsHost {
    let app = session.app().clone();
    DiagnosticsHost {
        runner: Rc::new(DiagnosticsEffects {
            session: session.clone(),
        }),
        open_folder: Rc::new(move |file: PathBuf, cx| {
            let parent = parent_for_active_window(cx);
            let app = app.clone();
            Box::pin(async move {
                let parent = parent.await;
                let folders = Arc::new(AshpdPortals);
                let work = run_on(&app, async move {
                    open_folder_with(&*folders, &file, parent).await
                });
                work.await.unwrap_or(Err(LinkOpenError::Failed))
            })
        }),
        clipboard: Rc::new(SystemClipboard),
    }
}
