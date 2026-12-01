//! Editor effects through a fake port: chooser cancellation and saving only
//! edited fields.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_core::profile::GameProfile;
use crosshook_view_model::profile::editor::{
    AutoPopulateResult, EditorContext, EditorEffect, EditorIntent, OpenTarget, PickerSpec,
    ProfileField, ProtonInstallOption,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind, ViewModel};

use super::*;

#[derive(Default)]
struct FakePort {
    imported: RefCell<Vec<(String, ArtKind)>>,
    fetched: RefCell<Vec<(String, ArtKind)>>,
    saved: RefCell<Vec<(String, GameProfile)>>,
}

fn unused<T: 'static>() -> LocalFuture<Result<T, ServiceError>> {
    Box::pin(ready(Err(ServiceError::new(
        ServiceErrorKind::Internal,
        "unused",
    ))))
}

impl ProfileEditorPort for Rc<FakePort> {
    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>> {
        unused()
    }
    fn load_profile(&self, _: String) -> LocalFuture<Result<GameProfile, ServiceError>> {
        unused()
    }
    fn list_proton_installs(
        &self,
        _: Option<String>,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        unused()
    }
    fn auto_populate(
        &self,
        _: String,
        _: String,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        unused()
    }
    fn import_art(&self, path: String, kind: ArtKind) -> LocalFuture<Result<String, ServiceError>> {
        self.imported.borrow_mut().push((path, kind));
        Box::pin(ready(Ok("/media/imported.png".into())))
    }
    fn fetch_art(
        &self,
        app_id: String,
        kind: ArtKind,
    ) -> LocalFuture<Result<Option<String>, ServiceError>> {
        self.fetched.borrow_mut().push((app_id, kind));
        Box::pin(ready(Ok(Some("/cache/cover.png".into()))))
    }
    fn save(&self, name: String, profile: GameProfile) -> LocalFuture<Result<(), ServiceError>> {
        self.saved.borrow_mut().push((name, profile));
        Box::pin(ready(Ok(())))
    }
}

struct Chooser(Result<Option<String>, ServiceError>);

impl FileChooser for Chooser {
    fn choose(&self, _: PickerSpec) -> LocalFuture<Result<Option<String>, ServiceError>> {
        Box::pin(ready(self.0.clone()))
    }
}

fn run(
    port: &Rc<FakePort>,
    chooser: Result<Option<String>, ServiceError>,
    effect: EditorEffect<ProfileBase>,
) -> Option<ProfileEditorIntent> {
    let runner = ProfileEditorEffects::runner(port.clone(), Rc::new(Chooser(chooser)));
    futures_lite_block_on(runner.run(effect))
}

/// Polls a future that resolves without waiting (every fake answers at once).
fn futures_lite_block_on<T>(future: LocalFuture<T>) -> T {
    use std::task::{Context, Poll, Waker};
    let mut future = future;
    let mut cx = Context::from_waker(Waker::noop());
    match future.as_mut().poll(&mut cx) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("fake effects resolve immediately"),
    }
}

/// An editor with a new profile open through the runner's `CreateProfile`.
fn open_new(port: &Rc<FakePort>) -> ProfileEditorModel {
    let mut editor = ProfileEditorModel::default();
    let create = editor.reduce(EditorIntent::Open(OpenTarget::New)).remove(0);
    let loaded = run(port, Ok(None), create).expect("loaded");
    editor.reduce(loaded);
    editor
}

#[test]
fn a_cancelled_chooser_leaves_the_path_unchanged() {
    let port = Rc::new(FakePort::default());
    let mut editor = open_new(&port);
    let field = ProfileField::ExecutablePath;
    editor.reduce(EditorIntent::SetText {
        field,
        value: "/games/current.exe".to_owned(),
    });
    let browse = editor.reduce(EditorIntent::Browse(field)).remove(0);
    let cancelled = run(&port, Ok(None), browse).expect("chooser completion");
    assert!(editor.reduce(cancelled).is_empty());
    assert_eq!(
        editor.draft().identity.executable_path,
        "/games/current.exe"
    );
    assert_eq!(editor.field_error(field), None);
    assert!(port.saved.borrow().is_empty());
}

#[test]
fn art_import_uses_the_portal_result_without_a_second_save_path() {
    let port = Rc::new(FakePort::default());
    let effect = open_new(&port)
        .reduce(EditorIntent::ImportArt(ProfileField::CoverArtPath))
        .remove(0);
    let answer = run(&port, Ok(Some("/home/deck/cover.png".into())), effect);
    assert!(matches!(
        answer,
        Some(EditorIntent::ArtImported {
            field: ProfileField::CoverArtPath,
            result: Ok(Some(path)),
            ..
        }) if path == "/media/imported.png"
    ));
    assert_eq!(
        *port.imported.borrow(),
        [("/home/deck/cover.png".into(), ArtKind::Cover)]
    );
    assert!(port.saved.borrow().is_empty());
}

#[test]
fn art_fetch_uses_the_requested_kind_and_never_saves() {
    let port = Rc::new(FakePort::default());
    let mut editor = open_new(&port);
    editor.reduce(EditorIntent::SetText {
        field: ProfileField::RuntimeSteamAppId,
        value: "440".into(),
    });
    let effect = editor
        .reduce(EditorIntent::FetchArt(ProfileField::BackgroundArtPath))
        .remove(0);
    let answer = run(&port, Ok(None), effect);
    assert!(matches!(
        answer,
        Some(EditorIntent::ArtFetched {
            field: ProfileField::BackgroundArtPath,
            result: Ok(Some(_)),
            ..
        })
    ));
    assert_eq!(
        *port.fetched.borrow(),
        [("440".into(), ArtKind::Background)]
    );
    assert!(port.saved.borrow().is_empty());
}

#[test]
fn save_applies_only_the_edited_fields_to_the_new_profile() {
    let port = Rc::new(FakePort::default());
    let mut editor = open_new(&port);
    for (field, value) in [
        (ProfileField::ProfileName, "Alpha"),
        (ProfileField::GameName, "Edited"),
        (ProfileField::ExecutablePath, "/g/a.exe"),
    ] {
        editor.reduce(EditorIntent::SetText {
            field,
            value: value.to_owned(),
        });
    }
    let save = editor.reduce(EditorIntent::Save).remove(0);
    let answer = run(&port, Ok(None), save);
    assert!(matches!(
        answer,
        Some(EditorIntent::SaveFinished { result: Ok(()), .. })
    ));
    let saved = port.saved.borrow();
    let (name, profile) = &saved[0];
    assert_eq!(name, "Alpha");
    let mut expected = empty_profile();
    expected.game.name = "Edited".to_owned();
    expected.game.executable_path = "/g/a.exe".to_owned();
    expected.runtime.working_directory = "/g".to_owned();
    assert_eq!(profile, &expected);
}
