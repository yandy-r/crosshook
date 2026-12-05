//! Keyboard walks through the Install and Update forms, and gamepad B on the Install
//! confirmation and review (YAN-905).

use crosshook_view_model::install::{
    InstallField, InstallIntent, InstallStage, InstallStep, InstallTab, UpdateField, UpdateIntent,
};
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::overlay::DismissOverlayBack;
use gpui::TestAppContext;

use super::tests_support::*;
use super::{INSTALL_PREFIX, UPDATE_PREFIX};
use crate::bridge::{GeneratedProfile, InstalledGame};
use crate::shell::Route;
use crosshook_view_model::install::InstallResult;

impl Opened<'_> {
    pub(super) fn focused(&self) -> Option<String> {
        self.shell.read_with(self.cx, |shell, _| {
            shell
                .focus()
                .zones()
                .focused()
                .map(|id| id.as_str().to_owned())
        })
    }

    /// Focuses `id`, then presses Tab `steps` times; returns every control focus visited.
    fn tab_walk(&mut self, id: &str, steps: usize) -> Vec<String> {
        let target = FocusId::from(id.to_owned());
        let reached = self.shell.update_in(self.cx, |shell, window, cx| {
            shell.focus_control(&target, window, cx)
        });
        assert!(reached, "{id} is drawn");
        self.cx.run_until_parked();
        let mut walk = vec![self.focused().expect("focused")];
        for _ in 0..steps {
            self.key("tab");
            walk.extend(self.focused());
        }
        walk
    }
}

/// The ids a form's text field draws: the input and, with a chooser, its Browse button.
fn field_ids(prefix: &str, id: &str, browse: bool) -> Vec<String> {
    let input = format!("{prefix}{id}");
    let mut ids = vec![input.clone()];
    if browse {
        ids.push(format!("{input}.browse"));
    }
    ids
}

fn assert_reached(walk: &[String], expected: &[String]) {
    for control in expected {
        assert!(walk.contains(control), "{control} not reached: {walk:?}");
    }
}

#[gpui::test]
fn tab_walks_every_install_form_control(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    // Each step's fields, then the strip-independent footer actions.
    let steps = [
        (
            InstallStep::Identity,
            vec![InstallField::ProfileName, InstallField::DisplayName],
            vec!["runner_method"],
        ),
        (
            InstallStep::Runtime,
            vec![
                InstallField::ProtonPath,
                InstallField::PrefixPath,
                InstallField::WorkingDirectory,
            ],
            vec!["proton_path.installs", "proton_path.reload"],
        ),
        (
            InstallStep::Trainer,
            vec![InstallField::TrainerPath],
            vec![],
        ),
        (
            InstallStep::Media,
            vec![
                InstallField::CustomCoverArtPath,
                InstallField::CustomPortraitArtPath,
                InstallField::CustomBackgroundArtPath,
                InstallField::LauncherIconPath,
            ],
            vec![],
        ),
        (
            InstallStep::InstallerReview,
            vec![
                InstallField::InstallerPath,
                InstallField::InstalledGameExecutablePath,
            ],
            vec!["env.add"],
        ),
    ];
    let mut walk = Vec::new();
    for (index, (step, fields, controls)) in steps.into_iter().enumerate() {
        o.step(step);
        let mut expected = Vec::new();
        for field in fields {
            expected.extend(field_ids(
                INSTALL_PREFIX,
                field.id(),
                field.picker().is_some(),
            ));
        }
        expected.extend(controls.iter().map(|c| format!("{INSTALL_PREFIX}{c}")));
        expected.extend(["start", "reset"].map(|c| format!("{INSTALL_PREFIX}{c}")));
        // From the selected step tab, Tab enters the step, then the footer.
        walk = o.tab_walk(&format!("install.game.steps.{index}"), expected.len() + 4);
        assert_reached(&walk, &expected);
        // Disabled actions (no run to cancel or review, no Lutris port) are no Tab stops.
        for idle in ["cancel", "review", "lutris"] {
            let id = format!("{INSTALL_PREFIX}{idle}");
            assert!(!walk.contains(&id), "{id} is disabled: {walk:?}");
        }
    }
    let at = |id: &str| walk.iter().position(|each| each == id).unwrap();
    assert!(at(&format!("{INSTALL_PREFIX}start")) < at(&format!("{INSTALL_PREFIX}reset")));
    // Shift+Tab walks back.
    o.key("shift-tab");
    let back = o.focused().expect("focused");
    o.key("tab");
    assert_ne!(o.focused().as_deref(), Some(back.as_str()));
}

#[gpui::test]
fn tab_walks_every_update_form_control(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned()];
    let mut o = open(cx, InstallFake::default(), update, ReviewFake::default());
    o.select_tab(InstallTab::Update);
    o.send_update(UpdateIntent::SelectProfile {
        name: "alpha".to_owned(),
    });
    o.send_update(UpdateIntent::SetField {
        field: UpdateField::UpdaterPath,
        value: UPDATER.to_owned(),
    });
    let mut expected = vec![format!("{UPDATE_PREFIX}profile")];
    for field in [
        UpdateField::UpdaterPath,
        UpdateField::ProtonPath,
        UpdateField::PrefixPath,
    ] {
        expected.extend(field_ids(
            UPDATE_PREFIX,
            field.id(),
            field.picker().is_some(),
        ));
    }
    for control in [
        "proton_path.installs",
        "proton_path.reload",
        "start",
        "reset",
    ] {
        expected.push(format!("{UPDATE_PREFIX}{control}"));
    }
    let walk = o.tab_walk(&expected[0].clone(), expected.len() + 4);
    assert_reached(&walk, &expected);
    let cancel = format!("{UPDATE_PREFIX}cancel");
    assert!(!walk.contains(&cancel), "nothing runs: {walk:?}");
    assert!(
        walk.iter().all(|id| !id.starts_with(INSTALL_PREFIX)),
        "the Install tab's controls are not drawn: {walk:?}"
    );
}

fn installed() -> InstalledGame {
    InstalledGame {
        result: InstallResult {
            succeeded: true,
            message: "Installer completed. Review the generated profile.".to_owned(),
            helper_log_path: LOG.to_owned(),
            profile_name: "game".to_owned(),
            needs_executable_confirmation: true,
            discovered_game_executable_candidates: vec!["/pfx/drive_c/Game/Game.exe".to_owned()],
            executable_path: "/pfx/drive_c/Game/Game.exe".to_owned(),
            working_directory: "/pfx/drive_c/Game".to_owned(),
        },
        profile: GeneratedProfile::for_test("/pfx/drive_c/Game/Game.exe", "/pfx/drive_c/Game"),
    }
}

#[gpui::test]
fn gamepad_b_declines_the_install_confirm_and_hides_the_review(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.send_install(InstallIntent::InstallPressed);
    assert_eq!(o.overlay_depth(), 1, "Install asks for confirmation");
    // B declines even after Confirm armed: nothing is validated or started.
    o.cx.executor()
        .advance_clock(crosshook_widgets::overlay::CONFIRM_ARM_DELAY);
    o.cx.run_until_parked();
    o.cx.dispatch_action(DismissOverlayBack);
    o.cx.run_until_parked();
    assert_eq!(o.overlay_depth(), 0);
    assert_eq!(o.stage(), InstallStage::Idle);
    assert_eq!(o.install.calls(), ["proton", "prefix"]);
    let route = o.shell.read_with(o.cx, |shell, _| shell.route());
    assert_eq!(route, Route::Install, "B closed the dialog, not the page");

    // The run's review: B hides it (a clean draft asks nothing) and saves nothing.
    o.start();
    o.install.finish(0, Some(Ok(installed())));
    o.cx.run_until_parked();
    assert!(o.review_open());
    o.cx.dispatch_action(DismissOverlayBack);
    o.cx.run_until_parked();
    assert!(!o.review_open());
    assert_eq!(o.overlay_depth(), 0);
    assert!(o.review.calls().is_empty(), "nothing was saved");
    assert_eq!(o.stage(), InstallStage::ReviewRequired);
    assert_eq!(
        o.shell.read_with(o.cx, |shell, _| shell.route()),
        Route::Install
    );
}
