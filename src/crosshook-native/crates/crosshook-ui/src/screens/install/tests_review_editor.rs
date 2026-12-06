//! The install review's full profile editing (YAN-3041; Classic
//! `ProfileReviewModal` over `ProfileFormSections`): the editor's sections
//! open seeded with the review base, an edit there dirties the review and
//! supersedes a pending save, and the save replays only those edits.

use crosshook_view_model::profile::editor::{EditorIntent, LoadState, ProfileField};
use gpui::TestAppContext;

use super::tests_install::installed;
use super::tests_support::*;
use crate::shell::Route;

fn open_with_editor<'a>(
    cx: &'a mut TestAppContext,
    app: &crate::testing::FixtureApp,
) -> Opened<'a> {
    let (install, update, review) = (
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    let mut host = shell_host(&install, &update, &review);
    host.install.as_mut().unwrap().review_editor =
        Some(crate::testing::isolated_review_factory(app));
    let (shell, cx) = open_shell(cx, host, Route::Install);
    let screen = shell
        .read_with(cx, |shell, _| shell.install().cloned())
        .expect("the Install screen is built");
    Opened {
        shell,
        screen,
        install,
        update,
        review,
        cx,
    }
}

impl Opened<'_> {
    fn review_editor(
        &self,
    ) -> Option<gpui::Entity<crate::screens::profiles::editor::ProfileEditorView>> {
        self.screen
            .read_with(self.cx, |screen, _| screen.install.review.editor_view())
    }

    fn focused_id(&self) -> Option<String> {
        self.shell.read_with(self.cx, |shell, _| {
            shell
                .focus()
                .zones()
                .focused()
                .map(|id| id.as_str().to_owned())
        })
    }

    /// Presses Tab until `id` has focus (bounded).
    fn tab_to(&mut self, id: &str) {
        let mut seen = Vec::new();
        for _ in 0..80 {
            seen.extend(self.focused_id());
            if self.focused_id().as_deref() == Some(id) {
                return;
            }
            self.key("tab");
        }
        panic!("{id} not reached by Tab; walk {seen:?}");
    }

    fn finish_install(&mut self) {
        self.fill();
        self.start();
        self.install.finish(0, Some(Ok(installed("game"))));
        self.cx.run_until_parked();
        self.cx.update(gpui_kit::test::TestWindowExt::render_frame);
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn the_review_embeds_the_profile_editor_seeded_with_the_review_base(cx: &mut TestAppContext) {
    let app = crate::testing::fixture_app().unwrap();
    let mut o = open_with_editor(cx, &app);
    o.finish_install();
    assert!(o.review_open());
    let editor = o.review_editor().expect("the review draws the editor");
    let (state, game, exe) = editor.read_with(o.cx, |view, _| {
        let editor = view.editor();
        (
            editor.load_state().clone(),
            editor.draft().identity.game_name.clone(),
            editor.draft().identity.executable_path.clone(),
        )
    });
    assert_eq!(state, LoadState::Ready);
    assert_eq!(game, "Game");
    assert_eq!(exe, "/pfx/drive_c/Game/Game.exe");
    assert!(!o
        .screen
        .read_with(o.cx, |screen, _| screen.install.review.is_dirty()));
}

#[gpui::test]
fn an_editor_edit_dirties_the_review_and_reaches_the_saved_profile(cx: &mut TestAppContext) {
    let app = crate::testing::fixture_app().unwrap();
    let mut o = open_with_editor(cx, &app);
    o.review.0.borrow_mut().hold = true;
    o.finish_install();
    o.key("enter");
    assert_eq!(o.review.calls(), ["save:game"]);
    let editor = o.review_editor().unwrap();
    editor.update(o.cx, |view, cx| {
        view.send(
            EditorIntent::SetText {
                field: ProfileField::TrainerPath,
                value: "/trainers/aurora.exe".to_owned(),
            },
            cx,
        );
    });
    o.cx.run_until_parked();
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.install.review.is_dirty()));
    // The pending save is superseded: its late success keeps the review open.
    o.review.resolve(0);
    o.cx.run_until_parked();
    assert!(o.review_open());
    // A page edit made after the review opened still applies.
    o.set(
        crosshook_view_model::install::InstallField::CustomCoverArtPath,
        "/art/late.png",
    );
    o.screen
        .update(o.cx, super::InstallScreen::save_review_for_test);
    o.review.resolve(1);
    o.cx.run_until_parked();
    assert!(!o.review_open());
    let profiles = o.review.0.borrow().profiles.clone();
    let saved = profiles.last().unwrap().game_profile();
    assert_eq!(saved.trainer.path, "/trainers/aurora.exe");
    assert_eq!(saved.game.custom_cover_art_path, "/art/late.png");
    assert_eq!(saved.game.executable_path, "/pfx/drive_c/Game/Game.exe");
}

#[gpui::test]
fn the_review_with_the_editor_is_clean_and_keeps_focus_in_the_dialog(cx: &mut TestAppContext) {
    use crate::screens::a11y_names::{audit, recorded as names};
    cx.update(crate::a11y_support::record);
    let app = crate::testing::fixture_app().unwrap();
    let mut o = open_with_editor(cx, &app);
    o.finish_install();
    let report = audit(o.cx, Some("overlay."));
    report.assert_clean();
    let nodes = names(o.cx);
    // The editor's trainer field and the review's environment table are in it.
    assert!(
        nodes
            .iter()
            .any(|(key, _, _)| key == &format!("{}.add", super::review_modal::REVIEW_ENV_ID)),
        "the review draws its environment table"
    );
    // Tab walks stay inside the dialog.
    for _ in 0..40 {
        o.key("tab");
        let focused = o.shell.read_with(o.cx, |shell, _| {
            shell
                .focus()
                .zones()
                .focused()
                .map(|id| id.as_str().to_owned())
        });
        let focused = focused.expect("the review holds focus");
        assert!(
            focused.starts_with("overlay.")
                || focused.starts_with("profile-editor.")
                || focused.starts_with("install.review."),
            "Tab left the review: {focused}"
        );
    }
}

#[gpui::test]
fn an_env_edit_in_the_review_reaches_the_launch_draft_and_the_save(cx: &mut TestAppContext) {
    let app = crate::testing::fixture_app().unwrap();
    let mut o = open_with_editor(cx, &app);
    o.finish_install();
    // Reach the review's table from the keyboard (focus stays in the dialog).
    let env = super::review_modal::REVIEW_ENV_ID;
    o.tab_to(&format!("{env}.add"));
    o.key("enter");
    o.tab_to(&format!("{env}.0.key"));
    o.cx.simulate_input("PROTON_LOG");
    o.cx.run_until_parked();
    o.screen
        .update(o.cx, super::InstallScreen::save_review_for_test);
    o.cx.run_until_parked();
    let profiles = o.review.0.borrow().profiles.clone();
    let saved = profiles.last().expect("saved").game_profile();
    assert!(saved.launch.custom_env_vars.contains_key("PROTON_LOG"));
}

#[gpui::test]
fn the_reviews_executable_reaches_the_editor(cx: &mut TestAppContext) {
    let app = crate::testing::fixture_app().unwrap();
    let mut o = open_with_editor(cx, &app);
    o.finish_install();
    // A page-side edit of the final executable is mirrored into the editor.
    o.set(
        crosshook_view_model::install::InstallField::InstalledGameExecutablePath,
        "/pfx/drive_c/Game/Other.exe",
    );
    o.cx.update(gpui_kit::test::TestWindowExt::render_frame);
    o.cx.run_until_parked();
    let editor = o.review_editor().unwrap();
    let exe = editor.read_with(o.cx, |view, _| {
        view.editor().draft().identity.executable_path.clone()
    });
    assert_eq!(exe, "/pfx/drive_c/Game/Other.exe");
}

#[gpui::test]
fn an_env_only_edit_dirties_the_review(cx: &mut TestAppContext) {
    let app = crate::testing::fixture_app().unwrap();
    let mut o = open_with_editor(cx, &app);
    o.finish_install();
    let dirty = |o: &Opened<'_>| {
        o.screen
            .read_with(o.cx, |screen, _| screen.install.review.is_dirty())
    };
    assert!(!dirty(&o));
    o.screen.update(o.cx, |screen, cx| {
        screen.send_launch(
            crosshook_view_model::install::launch_draft::InstallLaunchIntent::Env(
                crosshook_view_model::launch::options::EnvDraftIntent::AddRow,
            ),
            cx,
        );
        screen.send_launch(
            crosshook_view_model::install::launch_draft::InstallLaunchIntent::Env(
                crosshook_view_model::launch::options::EnvDraftIntent::SetKey {
                    id: crosshook_view_model::launch::options::EnvRowId(0),
                    key: "PROTON_LOG".to_owned(),
                },
            ),
            cx,
        );
    });
    o.cx.run_until_parked();
    assert!(
        dirty(&o),
        "Classic asks before hiding a review with env edits"
    );
}

#[gpui::test]
fn hiding_drops_an_unedited_editor_and_reseeds_it(cx: &mut TestAppContext) {
    let app = crate::testing::fixture_app().unwrap();
    let mut o = open_with_editor(cx, &app);
    o.finish_install();
    let first = o.review_editor().unwrap();
    o.key("escape"); // a clean review hides at once
    assert!(!o.review_open());
    assert!(o.review_editor().is_none(), "an unedited editor is dropped");
    // Reopened, it reseeds from the live form.
    o.set(
        crosshook_view_model::install::InstallField::DisplayName,
        "Renamed Game",
    );
    o.send_install(crosshook_view_model::install::InstallIntent::OpenReviewPressed);
    o.cx.update(gpui_kit::test::TestWindowExt::render_frame);
    o.cx.run_until_parked();
    let second = o.review_editor().unwrap();
    assert_ne!(first.entity_id(), second.entity_id());
    let game = second.read_with(o.cx, |view, _| {
        view.editor().draft().identity.game_name.clone()
    });
    assert_eq!(game, "Renamed Game");
}

/// YAN-3237: the editor's sections arrive one per frame once the profile has
/// loaded (two first, so the first one keeps its heading), and the review's
/// environment table follows the last one, so the review never builds the
/// whole form in one frame.
#[gpui::test]
fn the_editor_sections_arrive_one_per_frame(cx: &mut TestAppContext) {
    use crosshook_view_model::profile::editor::EditorSection;
    cx.update(crate::a11y_support::record);
    let app = crate::testing::fixture_app().unwrap();
    let mut o = open_with_editor(cx, &app);
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    o.cx.update(gpui_kit::test::TestWindowExt::render_frame);
    o.cx.run_until_parked();
    let drawn = o.screen.read_with(o.cx, |screen, _| {
        screen.install.review.editor_sections_drawn()
    });
    let last = EditorSection::ALL.len() + 1;
    let ramp: Vec<usize> = (2..=last).collect();
    assert_eq!(
        drawn[..ramp.len()],
        ramp[..],
        "one more section per draw: {drawn:?}"
    );
    assert!(drawn[ramp.len()..].iter().all(|n| *n == last), "{drawn:?}");
    let add = format!("{}.add", super::review_modal::REVIEW_ENV_ID);
    let env_drawn = o.cx.update(|_, cx| {
        crosshook_widgets::a11y::snapshot::tree(cx)
            .1
            .iter()
            .any(|(key, _)| *key == add)
    });
    assert!(env_drawn, "the environment table follows the last section");

    // An edited editor is kept when the review hides; reopened, it draws its
    // sections progressively again.
    let editor = o.review_editor().unwrap();
    editor.update(o.cx, |view, cx| {
        view.send(
            EditorIntent::SetText {
                field: ProfileField::TrainerPath,
                value: "/trainers/aurora.exe".to_owned(),
            },
            cx,
        );
    });
    o.cx.run_until_parked();
    o.key("escape");
    o.confirm();
    assert!(!o.review_open());
    o.send_install(crosshook_view_model::install::InstallIntent::OpenReviewPressed);
    o.cx.update(gpui_kit::test::TestWindowExt::render_frame);
    o.cx.run_until_parked();
    let reopened = o.screen.read_with(o.cx, |screen, _| {
        screen.install.review.editor_sections_drawn()
    });
    let restart = reopened
        .iter()
        .rposition(|n| *n == 2)
        .expect("the reopened review starts with two sections");
    assert!(restart >= drawn.len(), "{reopened:?}");
    assert!(
        reopened[restart..].starts_with(&ramp[..ramp.len() - 1]),
        "the reopened review ramps up again: {reopened:?}"
    );
}
