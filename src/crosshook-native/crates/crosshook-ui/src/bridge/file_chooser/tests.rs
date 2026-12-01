// These tests run the dialog bridge on a test thread with a fake portal.
#![allow(clippy::disallowed_methods)]

use std::cell::RefCell;
use std::path::PathBuf;

use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::editor::ProfileField;

use super::*;
use crate::bridge::dialogs::pick_with;
use crate::bridge::portal_parent::ParentWindow;
use crate::bridge::portals::{FilePortal, PortalError, PortalPick, SendFuture};
use crate::platform::dialogs::{DialogKind, RecentList, TypedPathError};

struct FakePortal(Result<PortalPick, PortalError>);

impl FilePortal for FakePortal {
    fn pick<'a>(
        &'a self,
        _: &'a FileDialogRequest,
        _: Option<&'a ParentWindow>,
    ) -> SendFuture<'a, Result<PortalPick, PortalError>> {
        Box::pin(std::future::ready(self.0.clone()))
    }
}

struct TestDialogs {
    request: RefCell<Option<FileDialogRequest>>,
    portal: Rc<FakePortal>,
}

impl FileDialogs for TestDialogs {
    fn pick(&self, request: FileDialogRequest, _: &mut App) -> LocalFuture<PickOutcome> {
        self.request.replace(Some(request.clone()));
        let portal = self.portal.clone();
        Box::pin(async move { pick_with(portal.as_ref(), request, None).await })
    }

    fn resolve_typed(
        &self,
        _: FileDialogRequest,
        _: String,
    ) -> LocalFuture<Result<crosshook_view_model::file_dialog::TypedPath, TypedPathError>> {
        panic!("the editor's path field handles typing")
    }

    fn remember(&self, _: RecentList, _: Vec<PathBuf>) {
        panic!("a browse pick must not persist anything")
    }
}

fn choose(
    cx: &mut gpui::TestAppContext,
    spec: PickerSpec,
    answer: Result<PortalPick, PortalError>,
) -> (FileDialogRequest, Result<Option<String>, ServiceError>) {
    let dialogs = Rc::new(TestDialogs {
        request: RefCell::new(None),
        portal: Rc::new(FakePortal(answer)),
    });
    let chooser = PortalFileChooser {
        dialogs: dialogs.clone(),
        cx: cx.update(|cx| cx.to_async()),
    };
    // Effects run inside an app update, so `choose` must not touch the app
    // until its future is polled.
    let chosen = cx.update(|_| chooser.choose(spec));
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(chosen);
    (dialogs.request.take().expect("dialog requested"), result)
}

#[gpui::test]
fn editor_picker_specs_match_the_classic_requests(cx: &mut gpui::TestAppContext) {
    use LaunchMethod::{Native, ProtonRun, SteamApplaunch};
    use ProfileField as F;

    let exe = [FileFilter::new("Windows Executable", &["exe"])];
    let images = [FileFilter::new("Images", &["png", "jpg", "jpeg"])
        .with_mime_types(&["image/png", "image/jpeg"])];
    let file = DialogKind::OpenFile { multiple: false };
    let dir = DialogKind::OpenDirectory;
    for (field, method, title, kind, filters) in [
        (
            F::ExecutablePath,
            Native,
            "Select Linux Game Executable",
            &file,
            &[][..],
        ),
        (
            F::ExecutablePath,
            SteamApplaunch,
            "Select Game Executable",
            &file,
            &exe,
        ),
        (
            F::ExecutablePath,
            ProtonRun,
            "Select Game Executable",
            &file,
            &exe,
        ),
        (
            F::SteamCompatdataPath,
            SteamApplaunch,
            "Select Steam Prefix Directory",
            &dir,
            &[],
        ),
        (
            F::RuntimePrefixPath,
            ProtonRun,
            "Select Proton Prefix Directory",
            &dir,
            &[],
        ),
        (
            F::WorkingDirectory,
            ProtonRun,
            "Select Working Directory",
            &dir,
            &[],
        ),
        (
            F::WorkingDirectory,
            Native,
            "Select Working Directory",
            &dir,
            &[],
        ),
        (
            F::SteamProtonPath,
            SteamApplaunch,
            "Select Proton Executable",
            &file,
            &[],
        ),
        (
            F::RuntimeProtonPath,
            ProtonRun,
            "Select Proton Executable",
            &file,
            &[],
        ),
        (
            F::TrainerPath,
            ProtonRun,
            "Select Trainer Executable",
            &file,
            &exe,
        ),
        (
            F::LauncherIconPath,
            SteamApplaunch,
            "Select Launcher Icon",
            &file,
            &images,
        ),
    ] {
        let spec = field.picker(method).expect("field has a picker");
        let (request, result) = choose(cx, spec, Ok(PortalPick::Cancelled));
        assert_eq!(request.title, title);
        assert_eq!(&request.kind, kind);
        assert_eq!(request.filters.as_slice(), filters);
        assert_eq!(request.recent, None);
        assert_eq!(result, Ok(None));
    }
}

#[gpui::test]
fn a_picked_sandbox_path_is_resolved_before_it_reaches_the_editor(cx: &mut gpui::TestAppContext) {
    let spec = ProfileField::ExecutablePath
        .picker(LaunchMethod::ProtonRun)
        .unwrap();
    let paths = vec![PathBuf::from("/run/host/home/deck/games/game.exe")];
    assert_eq!(
        choose(cx, spec, Ok(PortalPick::Paths(paths))).1,
        Ok(Some("/home/deck/games/game.exe".to_owned()))
    );
}

#[gpui::test]
fn a_missing_or_failed_portal_returns_the_inline_fallback_error(cx: &mut gpui::TestAppContext) {
    let spec = ProfileField::ExecutablePath
        .picker(LaunchMethod::ProtonRun)
        .unwrap();
    for error in [PortalError::Missing, PortalError::Failed] {
        let error = choose(cx, spec, Err(error)).1.unwrap_err();
        assert_eq!(error.kind, ServiceErrorKind::Unavailable);
        assert_eq!(error.message, CHOOSER_UNAVAILABLE);
    }
}
