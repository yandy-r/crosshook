//! Editor effects through a fake port: picked-path resolution, the
//! unavailable chooser, and the save applying only edited fields.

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
    resolved: RefCell<Vec<String>>,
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
    fn resolve_picked_path(&self, path: String) -> LocalFuture<Result<String, ServiceError>> {
        self.resolved.borrow_mut().push(path.clone());
        Box::pin(ready(Ok(path.replace("/run/host", ""))))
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

fn pick() -> EditorEffect<ProfileBase> {
    let port = Rc::new(FakePort::default());
    open_new(&port)
        .reduce(EditorIntent::Browse(ProfileField::WorkingDirectory))
        .remove(0)
}

#[test]
fn picked_paths_are_resolved_for_host_use() {
    let port = Rc::new(FakePort::default());
    let answer = run(&port, Ok(Some("/run/host/games/x".to_owned())), pick());
    assert!(matches!(
        answer,
        Some(EditorIntent::PathPicked { result: Ok(Some(path)), .. }) if path == "/games/x"
    ));
    assert_eq!(*port.resolved.borrow(), ["/run/host/games/x"]);
}

#[test]
fn a_dismissed_or_failed_chooser_resolves_nothing() {
    let port = Rc::new(FakePort::default());
    let answer = run(&port, Ok(None), pick());
    assert!(matches!(
        answer,
        Some(EditorIntent::PathPicked {
            result: Ok(None),
            ..
        })
    ));
    let answer = futures_lite_block_on(
        ProfileEditorEffects::runner(port.clone(), Rc::new(UnavailableChooser)).run(pick()),
    );
    assert!(matches!(
        answer,
        Some(EditorIntent::PathPicked { result: Err(ServiceError { kind: ServiceErrorKind::Unavailable, message }), .. })
            if message == CHOOSER_UNAVAILABLE
    ));
    assert!(port.resolved.borrow().is_empty());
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
