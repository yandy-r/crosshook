//! Accessible names on the Install, Update and Run executable forms (YAN-905): every field,
//! Browse button, select and action carries the name a screen reader reads.

use crosshook_view_model::install::{
    InstallField, InstallStep, InstallTab, RunField, UpdateField, UpdateIntent,
};
use gpui::{accesskit::Role, TestAppContext};

use crate::a11y_support::record;
use crate::screens::a11y_names::{assert_all_named, audit, named, recorded as names, Recorded};

use super::tests_install::installed;
use super::tests_support::*;
use super::{FOCUS_PREFIX, INSTALL_PREFIX, UPDATE_PREFIX};

/// A text or path field: the input is named by its label, its Browse button by the field.
fn assert_text_field(nodes: &[Recorded], id: &str, label: &str, browse: bool) {
    assert_eq!(
        named(nodes, &format!("{id}.kit")),
        (Role::TextInput, label.to_owned()),
        "{id}"
    );
    if browse {
        assert_eq!(
            named(nodes, &format!("{id}.browse")),
            (Role::Button, format!("Browse for {label}")),
            "{id}"
        );
    }
}

#[gpui::test]
fn every_install_form_control_has_an_accessible_name(cx: &mut TestAppContext) {
    cx.update(record);
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    // The `proton_run` form, step by step (only the selected step is drawn).
    let steps = [
        (
            InstallStep::Identity,
            vec![InstallField::ProfileName, InstallField::DisplayName],
        ),
        (
            InstallStep::Runtime,
            vec![
                InstallField::ProtonPath,
                InstallField::PrefixPath,
                InstallField::WorkingDirectory,
            ],
        ),
        (InstallStep::Trainer, vec![InstallField::TrainerPath]),
        (
            InstallStep::Media,
            vec![
                InstallField::CustomCoverArtPath,
                InstallField::CustomPortraitArtPath,
                InstallField::CustomBackgroundArtPath,
                InstallField::LauncherIconPath,
            ],
        ),
        (
            InstallStep::InstallerReview,
            vec![
                InstallField::InstallerPath,
                InstallField::InstalledGameExecutablePath,
            ],
        ),
    ];
    let mut named_total = 0;
    let mut nodes = names(o.cx);
    for (step, fields) in steps {
        o.step(step);
        nodes = names(o.cx);
        for field in fields {
            assert_text_field(
                &nodes,
                &format!("{INSTALL_PREFIX}{}", field.id()),
                field.label(),
                field.picker().is_some(),
            );
        }
        let controls: &[(&str, Role, &str)] = match step {
            InstallStep::Identity => &[("runner_method", Role::ComboBox, "Runner Method")],
            InstallStep::Runtime => &[
                (
                    "proton_path.installs",
                    Role::ComboBox,
                    "Detected Proton install",
                ),
                ("proton_path.reload", Role::Button, "Detect again"),
            ],
            _ => &[],
        };
        for (key, role, name) in controls {
            let key = format!("{INSTALL_PREFIX}{key}");
            assert_eq!(named(&nodes, &key), (*role, (*name).to_owned()), "{key}");
        }
        for (index, label) in steps_labels() {
            let id = format!("install.game.steps.{index}");
            assert_eq!(named(&nodes, &id), (Role::Tab, label.to_owned()), "{id}");
        }
        named_total += assert_all_named(&nodes, INSTALL_PREFIX);
    }
    for (key, role, name) in [
        ("cancel", Role::Button, "Cancel"),
        ("review", Role::Button, "Open Review"),
        ("reset", Role::Button, "Reset Form"),
    ] {
        let key = format!("{INSTALL_PREFIX}{key}");
        assert_eq!(named(&nodes, &key), (role, name.to_owned()), "{key}");
    }
    let action = o.screen.read_with(o.cx, |screen, _| {
        screen.install_model().action_label().to_owned()
    });
    assert_eq!(
        named(&nodes, &format!("{INSTALL_PREFIX}start")),
        (Role::Button, action)
    );
    assert_eq!(
        named(&nodes, &format!("{INSTALL_PREFIX}lutris")).0,
        Role::Button
    );
    assert!(named_total >= 30);
}

/// The step tabs' focus index and label, in strip order.
fn steps_labels() -> Vec<(usize, &'static str)> {
    InstallStep::ALL
        .iter()
        .enumerate()
        .map(|(index, step)| (index, step.label()))
        .collect()
}

#[gpui::test]
fn every_update_form_control_has_an_accessible_name(cx: &mut TestAppContext) {
    cx.update(record);
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned()];
    let mut o = open(cx, InstallFake::default(), update, ReviewFake::default());
    o.select_tab(InstallTab::Update);
    o.send_update(UpdateIntent::SelectProfile {
        name: "alpha".to_owned(),
    });
    let nodes = names(o.cx);
    for field in [
        UpdateField::UpdaterPath,
        UpdateField::ProtonPath,
        UpdateField::PrefixPath,
    ] {
        assert_text_field(
            &nodes,
            &format!("{UPDATE_PREFIX}{}", field.id()),
            field.label(),
            field.picker().is_some(),
        );
    }
    for (key, role, name) in [
        ("profile", Role::ComboBox, "Target Profile"),
        (
            "proton_path.installs",
            Role::ComboBox,
            "Detected Proton install",
        ),
        ("proton_path.reload", Role::Button, "Detect again"),
        ("cancel", Role::Button, "Cancel"),
    ] {
        let key = format!("{UPDATE_PREFIX}{key}");
        assert_eq!(named(&nodes, &key), (role, name.to_owned()), "{key}");
    }
    let action = o.screen.read_with(o.cx, |screen, _| {
        screen.update_model().action_label().to_owned()
    });
    assert_eq!(
        named(&nodes, &format!("{UPDATE_PREFIX}start")),
        (Role::Button, action)
    );
    assert_eq!(
        named(&nodes, &format!("{UPDATE_PREFIX}reset")).0,
        Role::Button
    );
    assert!(
        nodes
            .iter()
            .all(|(key, _, _)| !key.starts_with(INSTALL_PREFIX)),
        "only the selected tab is drawn"
    );
    assert!(assert_all_named(&nodes, UPDATE_PREFIX) >= 12);
}

#[gpui::test]
fn every_run_executable_form_control_has_an_accessible_name(cx: &mut TestAppContext) {
    cx.update(record);
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.select_tab(InstallTab::RunExecutable);
    let nodes = names(o.cx);
    for field in [
        RunField::ExecutablePath,
        RunField::ProtonPath,
        RunField::PrefixPath,
        RunField::WorkingDirectory,
    ] {
        // Every Run field draws its Browse button (disabled without a chooser).
        assert_text_field(
            &nodes,
            &format!("{FOCUS_PREFIX}{}", field.id()),
            field.label(),
            true,
        );
    }
    for (key, role, name) in [
        (
            "proton_path.installs",
            Role::ComboBox,
            "Detected Proton install",
        ),
        ("proton_path.reload", Role::Button, "Detect again"),
        ("cancel", Role::Button, "Cancel"),
        ("stop", Role::Button, "Stop"),
        ("reset", Role::Button, "Reset"),
    ] {
        let key = format!("{FOCUS_PREFIX}{key}");
        assert_eq!(named(&nodes, &key), (role, name.to_owned()), "{key}");
    }
    let action = o
        .screen
        .read_with(o.cx, |screen, _| screen.model.action_label().to_owned());
    assert_eq!(
        named(&nodes, &format!("{FOCUS_PREFIX}run")),
        (Role::Button, action)
    );
    assert!(assert_all_named(&nodes, FOCUS_PREFIX) >= 18);
}

/// Classic: routes.a11y.test.tsx › InstallPage accessibility › has no axe violations, for each
/// tab of the page.
#[gpui::test]
fn every_install_tab_has_no_accessibility_violations(cx: &mut TestAppContext) {
    cx.update(record);
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned()];
    let mut o = open(cx, InstallFake::default(), update, ReviewFake::default());
    for step in InstallStep::ALL {
        o.step(step);
        audit(o.cx, Some(INSTALL_PREFIX)).assert_clean();
    }
    for (tab, scope, controls) in [
        (InstallTab::Install, INSTALL_PREFIX, 8),
        (InstallTab::Update, UPDATE_PREFIX, 6),
        (InstallTab::RunExecutable, FOCUS_PREFIX, 12),
    ] {
        o.select_tab(tab);
        let report = audit(o.cx, Some(scope));
        report.assert_clean();
        assert!(
            report.interactive >= controls,
            "{tab:?}: {} controls",
            report.interactive
        );
    }
}

/// Classic: modals.a11y.test.tsx › ProfileReviewModal accessibility › has no axe violations when
/// open: the install review is a named modal dialog, every control in it is named, and Tab and
/// Shift+Tab never leave it.
#[gpui::test]
fn the_install_review_is_a_named_modal_dialog_that_traps_focus(cx: &mut TestAppContext) {
    cx.update(record);
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    assert!(o.review_open());
    assert_eq!(o.overlay_depth(), 1);

    let report = audit(o.cx, Some("overlay."));
    report.assert_clean();
    assert!(report.dialogs >= 1, "the review is a dialog");
    assert!(report.interactive > 0);
    let nodes = names(o.cx);
    let save = nodes
        .iter()
        .find(|(key, _, _)| key.starts_with("overlay.") && key.ends_with(".save"))
        .expect("the review's Save button")
        .clone();
    assert_eq!(save.1, Role::Button);
    let dialog = save.0.trim_end_matches("save").to_owned();
    assert!(assert_all_named(&nodes, &dialog) >= 3);

    let focused = |o: &Opened| {
        o.shell
            .read_with(o.cx, |shell, _| {
                shell
                    .focus()
                    .zones()
                    .focused()
                    .map(|id| id.as_str().to_owned())
            })
            .expect("the review holds focus")
    };
    for key in [
        "tab",
        "tab",
        "tab",
        "tab",
        "shift-tab",
        "shift-tab",
        "tab",
        "tab",
    ] {
        o.key(key);
        let now = focused(&o);
        assert!(
            now.starts_with(&dialog),
            "focus left the review after {key}: {now}"
        );
    }
}
