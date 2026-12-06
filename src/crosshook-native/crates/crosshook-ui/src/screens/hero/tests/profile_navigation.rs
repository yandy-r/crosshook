//! Drives shell history against the mounted editor with writes held open by the test.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use crosshook_view_model::profile::autosave::{AutosaveTone, ExternalChange, RevisionHash};
use crosshook_view_model::profile::editor::{
    empty_profile, EditorEffect, LoadState, LoadedProfile, ProfileDraft, ProfileField,
};
use crosshook_view_model::ServiceErrorKind;
use gpui::AppContext as _;
use tokio::sync::oneshot;

use super::*;
use crate::bridge::{
    draft_revision, EffectRunner, ProfileActionsPort, ProfileAutosavePort, ProfileBase,
    ProfileEditorArtHost, ProfileEditorIntent, ProfileEditorModel, ProfileEditorRuntime, SaveJob,
    SaveOutcome,
};
use crate::screens::profiles::editor::{field_focus_id, ProfileEditorView};
use crate::screens::profiles::workspace::ProfileWorkspaceView;

pub(super) struct NoChanges;

impl EventSource for NoChanges {
    type Item = ExternalChange;

    async fn next(&mut self) -> Option<ExternalChange> {
        std::future::pending().await
    }
}

#[derive(Default)]
pub(super) struct Saves {
    pending: VecDeque<(SaveJob, oneshot::Sender<SaveOutcome>)>,
    profiles: HashMap<String, Box<LoadedProfile<ProfileBase>>>,
    /// Exported-launcher checks the test answers with [`EditorBackend::answer_launcher`].
    launcher_checks: VecDeque<oneshot::Sender<Result<bool, ServiceError>>>,
}

#[derive(Clone)]
pub(super) struct EditorBackend(Rc<RefCell<Saves>>, Rc<RefCell<Backend>>);

impl EffectRunner<ProfileEditorModel> for EditorBackend {
    fn run(&self, effect: EditorEffect<ProfileBase>) -> LocalFuture<Option<ProfileEditorIntent>> {
        let EditorEffect::LoadProfile { request, name } = effect else {
            return Box::pin(ready(None));
        };
        let loaded = self
            .0
            .borrow()
            .profiles
            .get(&name)
            .cloned()
            .unwrap_or_else(|| {
                let mut profile = empty_profile();
                profile.game.name = "Alpha Quest".into();
                profile.game.executable_path = "/games/alpha/alpha.exe".into();
                let draft = ProfileDraft::from_profile(&profile, &name);
                Box::new(LoadedProfile {
                    name: Some(name),
                    base: ProfileBase::new_for_test(profile),
                    draft,
                })
            });
        Box::pin(ready(Some(ProfileEditorIntent::Loaded {
            request,
            result: Ok(loaded),
        })))
    }
}

impl ProfileEditorRuntime for EditorBackend {
    fn art_host(&self) -> Option<ProfileEditorArtHost> {
        None
    }
}

impl ProfileAutosavePort for EditorBackend {
    fn save(&self, job: SaveJob) -> LocalFuture<SaveOutcome> {
        let (respond, result) = oneshot::channel();
        self.0.borrow_mut().pending.push_back((job, respond));
        Box::pin(async move { result.await.expect("test answers each write") })
    }

    fn conflicting_fields(
        &self,
        _: String,
        _: ProfileDraft,
    ) -> LocalFuture<Result<Vec<ProfileField>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }
}

impl ProfileActionsPort for EditorBackend {
    fn list(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let backend = self.1.borrow();
        let names = backend
            .profile_cards
            .as_ref()
            .unwrap()
            .iter()
            .map(|card| card.name.clone())
            .collect();
        Box::pin(ready(Ok(names)))
    }

    fn rename(&self, from: String, to: String) -> LocalFuture<Result<bool, ServiceError>> {
        let mut backend = self.1.borrow_mut();
        let card = backend
            .profile_cards
            .as_mut()
            .unwrap()
            .iter_mut()
            .find(|card| card.name == from)
            .expect("renamed profile exists");
        card.name = to;
        Box::pin(ready(Ok(false)))
    }

    fn duplicate(&self, _: String) -> LocalFuture<Result<String, ServiceError>> {
        unreachable!("history should only autosave")
    }

    fn delete(&self, _: String) -> LocalFuture<Result<(), ServiceError>> {
        unreachable!("history should only autosave")
    }

    fn has_launcher(&self, _: String) -> LocalFuture<Result<bool, ServiceError>> {
        let (respond, result) = oneshot::channel();
        self.0.borrow_mut().launcher_checks.push_back(respond);
        Box::pin(async move { result.await.expect("test answers each launcher check") })
    }
}

impl EditorBackend {
    /// The Library's backend this editor shares with the shell.
    pub(super) fn library(&self) -> &Rc<RefCell<Backend>> {
        &self.1
    }

    /// Answers the oldest exported-launcher check (none exported).
    pub(super) fn answer_launcher(&self, cx: &mut VisualTestContext) {
        let respond = self
            .0
            .borrow_mut()
            .launcher_checks
            .pop_front()
            .expect("a pending launcher check");
        respond.send(Ok(false)).expect("workspace is still alive");
        settle(cx);
    }

    pub(super) fn answer(&self, expected: &str, success: bool, cx: &mut VisualTestContext) {
        self.respond(expected, success);
        settle(cx);
    }

    /// Answers the oldest pending write of `expected`: the file changed on disk.
    pub(super) fn respond_changed_on_disk(&self, expected: &str, cx: &mut VisualTestContext) {
        let (job, respond) = self
            .0
            .borrow_mut()
            .pending
            .pop_front()
            .unwrap_or_else(|| panic!("no pending write for {expected}"));
        assert_eq!(job.draft.identity.game_name, expected);
        let revision = RevisionHash::new("changed on disk".to_owned());
        respond
            .send(SaveOutcome::ChangedOnDisk { revision })
            .expect("editor is still alive");
        settle(cx);
    }

    /// Answers the oldest pending write of `expected` without drawing a frame (the answer
    /// may close the window).
    pub(super) fn respond(&self, expected: &str, success: bool) {
        let mut saves = self.0.borrow_mut();
        let (job, respond) = saves
            .pending
            .pop_front()
            .unwrap_or_else(|| panic!("no pending write for {expected}"));
        assert_eq!(job.name, "alpha");
        assert_eq!(job.draft.identity.game_name, expected);
        let outcome = if success {
            let revision = draft_revision(&job.base, &job.draft);
            let loaded = Box::new(LoadedProfile {
                name: Some(job.name.clone()),
                base: job.base,
                draft: job.draft,
            });
            saves.profiles.insert(job.name, loaded.clone());
            SaveOutcome::Committed { loaded, revision }
        } else {
            SaveOutcome::Failed(ServiceError::new(
                ServiceErrorKind::Io,
                "test write failure",
            ))
        };
        respond.send(outcome).expect("editor is still alive");
    }
}

pub(super) fn open_editor(
    cx: &mut TestAppContext,
) -> (
    Entity<Shell>,
    Entity<ProfileEditorView>,
    EditorBackend,
    &mut VisualTestContext,
) {
    open_editor_with(cx, |_, _| {}, |_| {})
}

/// The type of `open_editor_with`'s workspace hook (exchange, favorites).
pub(super) type AttachFn = fn(&mut ProfileWorkspaceView, &mut gpui::Context<ProfileWorkspaceView>);

/// Opens alpha's Profiles tab with the editor mounted; `configure` adjusts the shell host and
/// `attach` runs on each new workspace.
pub(super) fn open_editor_with(
    cx: &mut TestAppContext,
    attach: AttachFn,
    configure: impl FnOnce(&mut ShellHost),
) -> (
    Entity<Shell>,
    Entity<ProfileEditorView>,
    EditorBackend,
    &mut VisualTestContext,
) {
    let (mut host, harness) = shell_host();
    configure(&mut host);
    harness.backend.borrow_mut().profile_cards = Some(cards());
    let backend = EditorBackend(Rc::default(), harness.backend);
    let factory_backend = backend.clone();
    host.library.as_mut().unwrap().crud = Some(Rc::new(move |overlays, window, cx| {
        cx.new(|cx| {
            let mut view = ProfileWorkspaceView::new(
                Rc::new(factory_backend.clone()),
                factory_backend.clone(),
                NoChanges,
                factory_backend.clone(),
                Some(overlays),
                window,
                cx,
            );
            attach(&mut view, cx);
            view
        })
    }));
    let (shell, cx) = open_with_host(cx, host);
    enter_alpha(&shell, cx);
    focus(&shell, cx, EDIT_ID);
    cx.simulate_keystrokes("enter");
    settle(cx);
    let editor = hero(&shell, cx).read_with(cx, |hero, cx| {
        hero.profile_workspace().unwrap().read(cx).editor().clone()
    });
    assert!(
        cx.debug_bounds("profile-editor").is_some(),
        "editor is mounted in Hero"
    );
    assert_eq!(tab(&shell, cx), Some(HeroTab::Profiles));
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.editor().load_state(), &LoadState::Ready);
        assert_eq!(editor.editor().saved_name(), Some("alpha"));
    });
    (shell, editor, backend, cx)
}

pub(super) fn edit(editor: &Entity<ProfileEditorView>, value: &str, cx: &mut VisualTestContext) {
    editor.update(cx, |editor, cx| {
        editor.send(
            ProfileEditorIntent::SetText {
                field: ProfileField::GameName,
                value: value.into(),
            },
            cx,
        );
    });
    cx.run_until_parked();
}

#[gpui::test]
fn history_waits_for_the_mounted_editor_in_both_directions(cx: &mut TestAppContext) {
    let (shell, editor, backend, cx) = open_editor(cx);
    edit(&editor, "back", cx);

    // Keyboard history must stay inert while an editor text field owns focus.
    focus(&shell, cx, field_focus_id(ProfileField::GameName));
    cx.simulate_keystrokes("alt-left");
    settle(cx);
    assert!(backend.0.borrow().pending.is_empty());

    focus(&shell, cx, tab_focus_id(1));
    cx.simulate_keystrokes("alt-left");
    settle(cx);
    assert_eq!(tab(&shell, cx), Some(HeroTab::Profiles));
    assert!(!shell.read_with(cx, |shell, _| shell.can_go_forward()));
    // A later edit during the write must land before history advances.
    edit(&editor, "latest", cx);
    backend.answer("back", true, cx);
    assert_eq!(tab(&shell, cx), Some(HeroTab::Profiles));
    // This newer edit arrived after the flush requested the first snapshot.
    cx.executor().advance_clock(Duration::from_millis(350));
    cx.run_until_parked();
    backend.answer("latest", true, cx);
    // "Edit profile" was a history location (M3-08): Back returns to Overview.
    assert_eq!(tab(&shell, cx), Some(HeroTab::Overview));

    shell.update_in(cx, |shell, window, cx| {
        shell.go_forward(window, cx);
        shell.navigate(Route::Settings, window, cx);
        shell.go_back(window, cx);
    });
    settle(cx);
    assert_eq!(tab(&shell, cx), Some(HeroTab::Profiles));
    assert!(shell.read_with(cx, |shell, _| shell.can_go_forward()));

    edit(&editor, "forward", cx);
    shell.update_in(cx, Shell::go_forward);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.route()),
        Route::Library
    );
    backend.answer("forward", true, cx);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.route()),
        Route::Settings
    );
}

#[gpui::test]
fn direct_navigation_keeps_a_failed_draft_and_history_until_retry(cx: &mut TestAppContext) {
    let (shell, editor, backend, cx) = open_editor(cx);
    edit(&editor, "retained draft", cx);
    let history = shell.read_with(cx, |shell, _| shell.history().back_len());
    shell.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Settings, window, cx);
    });
    backend.answer("retained draft", false, cx);

    assert_eq!(tab(&shell, cx), Some(HeroTab::Profiles));
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.history().back_len()),
        history
    );
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.autosave_status().tone, AutosaveTone::Error);
        assert_eq!(editor.editor().draft().identity.game_name, "retained draft");
    });

    focus(&shell, cx, "profile-editor.autosave.action");
    cx.simulate_keystrokes("enter");
    backend.answer("retained draft", true, cx);
    assert_eq!(tab(&shell, cx), Some(HeroTab::Profiles));
    shell.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Settings, window, cx);
    });
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.route()),
        Route::Settings
    );
}

#[gpui::test]
fn palette_history_keeps_a_failed_profile_draft_until_retry(cx: &mut TestAppContext) {
    let (shell, editor, backend, cx) = open_editor(cx);
    focus(&shell, cx, tab_focus_id(1));
    edit(&editor, "palette draft", cx);

    let go_back = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("ctrl-k");
        cx.simulate_input("go back");
        cx.simulate_keystrokes("enter");
        settle(cx);
    };
    go_back(cx);
    assert_eq!(
        shell.read_with(cx, |shell, cx| shell.overlays().depth(cx)),
        0
    );
    backend.answer("palette draft", false, cx);
    assert_eq!(tab(&shell, cx), Some(HeroTab::Profiles));
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.autosave_status().tone, AutosaveTone::Error);
        assert_eq!(editor.editor().draft().identity.game_name, "palette draft");
    });

    focus(&shell, cx, "profile-editor.autosave.action");
    cx.simulate_keystrokes("enter");
    backend.answer("palette draft", true, cx);
    go_back(cx);
    assert_eq!(tab(&shell, cx), Some(HeroTab::Overview));
}

#[gpui::test]
fn shell_f2_opens_profile_rename(cx: &mut TestAppContext) {
    let (shell, _, _, cx) = open_editor(cx);
    focus(&shell, cx, tab_focus_id(1));
    cx.simulate_keystrokes("f2");
    assert_eq!(
        shell.read_with(cx, |shell, cx| shell.overlays().depth(cx)),
        1
    );
    cx.simulate_keystrokes("escape");
    assert_eq!(
        shell.read_with(cx, |shell, cx| shell.overlays().depth(cx)),
        0
    );
}

#[gpui::test]
fn changing_the_active_profile_waits_for_the_current_draft(cx: &mut TestAppContext) {
    let (shell, editor, backend, cx) = open_editor(cx);
    edit(&editor, "alternate", cx);
    focus(&shell, cx, card_focus_id(1));
    cx.simulate_keystrokes("enter");
    assert_eq!(
        editor.read_with(cx, |editor, _| editor
            .editor()
            .saved_name()
            .map(str::to_owned)),
        Some("alpha".to_owned())
    );
    backend.answer("alternate", true, cx);
    assert_eq!(
        editor.read_with(cx, |editor, _| editor
            .editor()
            .saved_name()
            .map(str::to_owned)),
        Some("alpha-coop".to_owned())
    );
}

fn rename_profile(shell: &Entity<Shell>, name: &str, cx: &mut VisualTestContext) {
    focus(shell, cx, "profile-workspace.rename");
    cx.simulate_keystrokes("enter");
    settle(cx);
    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input(name);
    cx.simulate_keystrokes("enter");
    settle(cx);
}

fn assert_selected_profile(
    shell: &Entity<Shell>,
    editor: &Entity<ProfileEditorView>,
    name: &str,
    cx: &mut VisualTestContext,
) {
    hero(shell, cx).read_with(cx, |hero, _| {
        assert_eq!(hero.view_model().active_profile(), Some(name));
    });
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.editor().saved_name(), Some(name));
    });
}

#[gpui::test]
fn renaming_the_hero_anchor_keeps_the_editor_and_history(cx: &mut TestAppContext) {
    let (shell, editor, _, cx) = open_editor(cx);
    rename_profile(&shell, "renamed", cx);
    assert_selected_profile(&shell, &editor, "renamed", cx);
    assert_eq!(tab(&shell, cx), Some(HeroTab::Profiles));
    shell.read_with(cx, |shell, _| {
        assert_eq!(
            shell.route_state().hero.as_ref().unwrap().profile,
            "renamed"
        );
    });

    shell.update_in(cx, Shell::go_back);
    settle(cx);
    // "Edit profile" was a history location (M3-08): Back returns to Overview.
    assert_eq!(tab(&shell, cx), Some(HeroTab::Overview));
    shell.update_in(cx, Shell::go_forward);
    settle(cx);
    assert_eq!(tab(&shell, cx), Some(HeroTab::Profiles));
    assert_selected_profile(&shell, &editor, "renamed", cx);
}

#[gpui::test]
fn undoing_an_alternate_rename_keeps_the_newly_selected_editor(cx: &mut TestAppContext) {
    let (shell, editor, backend, cx) = open_editor(cx);
    focus(&shell, cx, card_focus_id(1));
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_selected_profile(&shell, &editor, "alpha-coop", cx);
    rename_profile(&shell, "renamed", cx);
    assert_selected_profile(&shell, &editor, "renamed", cx);

    focus(&shell, cx, card_focus_id(0));
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_selected_profile(&shell, &editor, "alpha", cx);
    click_undo(cx);
    assert_eq!(
        backend.1.borrow().profile_cards.as_ref().unwrap()[2].name,
        "alpha-coop"
    );
    assert_selected_profile(&shell, &editor, "alpha", cx);
}

fn click_undo(cx: &mut VisualTestContext) {
    let undo_bounds = cx.update(|window, _| {
        gpui_base::test_support::snapshots(window)
            .into_iter()
            .find(|widget| widget.label() == Some("Undo"))
            .expect("rename offers Undo")
            .bounds()
    });
    cx.simulate_click(undo_bounds.center(), gpui::Modifiers::none());
    settle(cx);
}

#[gpui::test]
fn returning_from_settings_reopens_the_profile_restored_by_undo(cx: &mut TestAppContext) {
    let (shell, editor, _, cx) = open_editor(cx);
    rename_profile(&shell, "renamed", cx);
    assert_selected_profile(&shell, &editor, "renamed", cx);

    shell.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Settings, window, cx);
    });
    settle(cx);
    click_undo(cx);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.route()),
        Route::Settings
    );
    shell.update_in(cx, Shell::go_back);
    settle(cx);
    assert_eq!(tab(&shell, cx), Some(HeroTab::Profiles));
    assert_selected_profile(&shell, &editor, "alpha", cx);
}

fn leaving_waits_for_the_pending_edit(key: &str, cx: &mut TestAppContext) {
    let (shell, editor, backend, cx) = open_editor(cx);
    edit(&editor, key, cx);
    if key == "back" {
        focus(&shell, cx, BACK_ID);
        cx.simulate_keystrokes("enter");
    } else {
        focus(&shell, cx, card_focus_id(0));
        cx.simulate_keystrokes("escape");
    }
    settle(cx);
    assert_eq!(tab(&shell, cx), Some(HeroTab::Profiles), "{key} waits");
    backend.answer(key, true, cx);
    assert!(tab(&shell, cx).is_none(), "{key} leaves once written");
}

#[gpui::test]
fn back_writes_pending_edits_before_leaving_the_hero(cx: &mut TestAppContext) {
    leaving_waits_for_the_pending_edit("back", cx);
}

#[gpui::test]
fn escape_writes_pending_edits_before_leaving_the_hero(cx: &mut TestAppContext) {
    leaving_waits_for_the_pending_edit("escape", cx);
}
