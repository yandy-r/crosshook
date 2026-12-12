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
    remembered: RefCell<Vec<(RecentList, Vec<PathBuf>)>>,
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

    fn remember(&self, list: RecentList, paths: Vec<PathBuf>) {
        self.remembered.borrow_mut().push((list, paths));
    }
}

type Remembered = Vec<(RecentList, Vec<PathBuf>)>;

fn choose(
    cx: &mut gpui::TestAppContext,
    spec: PickerSpec,
    answer: Result<PortalPick, PortalError>,
) -> (FileDialogRequest, Result<Option<String>, ServiceError>) {
    let (request, result, _) = choose_and_remember(cx, spec, answer);
    (request, result)
}

/// Like [`choose`], also returning what the chooser added to recent files.
fn choose_and_remember(
    cx: &mut gpui::TestAppContext,
    spec: PickerSpec,
    answer: Result<PortalPick, PortalError>,
) -> (
    FileDialogRequest,
    Result<Option<String>, ServiceError>,
    Remembered,
) {
    let dialogs = Rc::new(TestDialogs {
        request: RefCell::new(None),
        portal: Rc::new(FakePortal(answer)),
        remembered: RefCell::new(Vec::new()),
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
    (
        dialogs.request.take().expect("dialog requested"),
        result,
        dialogs.remembered.take(),
    )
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
    for (field, method, title, kind, filters, recent) in [
        (
            F::ExecutablePath,
            Native,
            "Select Linux Game Executable",
            &file,
            &[][..],
            Some(RecentList::Game),
        ),
        (
            F::ExecutablePath,
            SteamApplaunch,
            "Select Game Executable",
            &file,
            &exe,
            Some(RecentList::Game),
        ),
        (
            F::ExecutablePath,
            ProtonRun,
            "Select Game Executable",
            &file,
            &exe,
            Some(RecentList::Game),
        ),
        (
            F::SteamCompatdataPath,
            SteamApplaunch,
            "Select Steam Prefix Directory",
            &dir,
            &[],
            None,
        ),
        (
            F::RuntimePrefixPath,
            ProtonRun,
            "Select Proton Prefix Directory",
            &dir,
            &[],
            None,
        ),
        (
            F::WorkingDirectory,
            ProtonRun,
            "Select Working Directory",
            &dir,
            &[],
            None,
        ),
        (
            F::WorkingDirectory,
            Native,
            "Select Working Directory",
            &dir,
            &[],
            None,
        ),
        (
            F::SteamProtonPath,
            SteamApplaunch,
            "Select Proton Executable",
            &file,
            &[],
            None,
        ),
        (
            F::RuntimeProtonPath,
            ProtonRun,
            "Select Proton Executable",
            &file,
            &[],
            None,
        ),
        (
            F::TrainerPath,
            ProtonRun,
            "Select Trainer Executable",
            &file,
            &exe,
            Some(RecentList::Trainer),
        ),
        (
            F::LauncherIconPath,
            SteamApplaunch,
            "Select Launcher Icon",
            &file,
            &images,
            None,
        ),
    ] {
        let spec = field.picker(method).expect("field has a picker");
        let (request, result) = choose(cx, spec, Ok(PortalPick::Cancelled));
        assert_eq!(request.title, title);
        assert_eq!(&request.kind, kind);
        assert_eq!(request.filters.as_slice(), filters);
        assert_eq!(request.recent, recent);
        assert_eq!(result, Ok(None));
    }
}

#[gpui::test]
fn a_confirmed_game_executable_pick_reaches_the_game_recent_list(cx: &mut gpui::TestAppContext) {
    for method in [LaunchMethod::ProtonRun, LaunchMethod::Native] {
        let spec = ProfileField::ExecutablePath.picker(method).unwrap();
        let paths = vec![PathBuf::from("/run/host/home/deck/games/game.exe")];
        let (_, result, remembered) = choose_and_remember(cx, spec, Ok(PortalPick::Paths(paths)));
        assert_eq!(result, Ok(Some("/home/deck/games/game.exe".to_owned())));
        assert_eq!(
            remembered,
            [(
                RecentList::Game,
                vec![PathBuf::from("/home/deck/games/game.exe")]
            )]
        );
    }
}

#[gpui::test]
fn a_confirmed_trainer_pick_reaches_the_trainer_recent_list(cx: &mut gpui::TestAppContext) {
    let spec = ProfileField::TrainerPath
        .picker(LaunchMethod::ProtonRun)
        .unwrap();
    let paths = vec![PathBuf::from("/home/deck/trainers/trainer.exe")];
    let (_, result, remembered) = choose_and_remember(cx, spec, Ok(PortalPick::Paths(paths)));
    assert_eq!(
        result,
        Ok(Some("/home/deck/trainers/trainer.exe".to_owned()))
    );
    assert_eq!(
        remembered,
        [(
            RecentList::Trainer,
            vec![PathBuf::from("/home/deck/trainers/trainer.exe")]
        )]
    );
}

#[gpui::test]
fn a_cancelled_failed_or_unlisted_pick_is_not_remembered(cx: &mut gpui::TestAppContext) {
    let game = ProfileField::ExecutablePath
        .picker(LaunchMethod::ProtonRun)
        .unwrap();
    for answer in [
        Ok(PortalPick::Cancelled),
        Err(PortalError::Missing),
        Err(PortalError::Failed),
    ] {
        assert_eq!(choose_and_remember(cx, game, answer).2, []);
    }
    let proton = ProfileField::RuntimeProtonPath
        .picker(LaunchMethod::ProtonRun)
        .unwrap();
    let paths = vec![PathBuf::from("/home/deck/proton/proton")];
    assert_eq!(
        choose_and_remember(cx, proton, Ok(PortalPick::Paths(paths))).2,
        []
    );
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

#[gpui::test]
fn a_confirmed_dll_pick_reaches_the_dll_recent_list(cx: &mut gpui::TestAppContext) {
    let spec = crosshook_view_model::hero::DLL_PICKER;
    let paths = vec![PathBuf::from("/home/deck/hooks/d3d9.dll")];
    let (request, result, remembered) = choose_and_remember(cx, spec, Ok(PortalPick::Paths(paths)));
    assert_eq!(request.title, "Select DLL");
    assert_eq!(request.filters, [FileFilter::new("DLL", &["dll"])]);
    assert_eq!(result, Ok(Some("/home/deck/hooks/d3d9.dll".to_owned())));
    assert_eq!(
        remembered,
        [(
            RecentList::Dll,
            vec![PathBuf::from("/home/deck/hooks/d3d9.dll")]
        )]
    );
}
