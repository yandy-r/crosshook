//! Accessible names on the Install, Update and Run executable forms (YAN-905): every field,
//! Browse button, select and action carries the name a screen reader reads.

use crosshook_view_model::install::{
    InstallField, InstallTab, RunField, UpdateField, UpdateIntent,
};
use crosshook_widgets::a11y::snapshot;
use gpui::{accesskit::Role, TestAppContext, VisualTestContext};

use super::tests_support::*;
use super::{FOCUS_PREFIX, INSTALL_PREFIX, UPDATE_PREFIX};

/// Each recorded control's key (its focus id), role and name, from a fresh frame.
pub(super) fn names(cx: &mut VisualTestContext) -> Vec<(String, Role, String)> {
    cx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    cx.run_until_parked();
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    keys.into_iter()
        .filter_map(|(key, id)| {
            let (_, node) = update.nodes.iter().find(|(node_id, _)| *node_id == id)?;
            Some((
                key,
                node.role(),
                node.label().unwrap_or_default().to_owned(),
            ))
        })
        .collect()
}

fn named(nodes: &[(String, Role, String)], key: &str) -> (Role, String) {
    nodes
        .iter()
        .find(|(k, _, _)| k == key)
        .map(|(_, role, name)| (*role, name.clone()))
        .unwrap_or_else(|| panic!("{key} is not drawn: {nodes:?}"))
}

/// Every recorded control under `prefix` has a non-blank name; returns how many there are.
fn assert_all_named(nodes: &[(String, Role, String)], prefix: &str) -> usize {
    let scoped: Vec<_> = nodes
        .iter()
        .filter(|(k, _, _)| k.starts_with(prefix))
        .collect();
    for (key, role, name) in &scoped {
        assert!(!name.trim().is_empty(), "{key} ({role:?}) has no name");
    }
    scoped.len()
}

/// A text or path field: the input is named by its label, its Browse button by the field.
fn assert_text_field(nodes: &[(String, Role, String)], id: &str, label: &str, browse: bool) {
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

fn recording(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
}

#[gpui::test]
fn every_install_form_control_has_an_accessible_name(cx: &mut TestAppContext) {
    recording(cx);
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.fill();
    let nodes = names(o.cx);
    // The `proton_run` form: identity, runtime, media and the optional details.
    for field in [
        InstallField::ProfileName,
        InstallField::DisplayName,
        InstallField::ProtonPath,
        InstallField::PrefixPath,
        InstallField::InstallerPath,
        InstallField::InstalledGameExecutablePath,
        InstallField::WorkingDirectory,
        InstallField::TrainerPath,
        InstallField::LauncherIconPath,
        InstallField::CustomCoverArtPath,
        InstallField::CustomPortraitArtPath,
        InstallField::CustomBackgroundArtPath,
    ] {
        assert_text_field(
            &nodes,
            &format!("{INSTALL_PREFIX}{}", field.id()),
            field.label(),
            field.picker().is_some(),
        );
    }
    for (key, role, name) in [
        ("runner_method", Role::ComboBox, "Runner Method"),
        (
            "proton_path.installs",
            Role::ComboBox,
            "Detected Proton install",
        ),
        ("proton_path.reload", Role::Button, "Detect again"),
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
    assert!(assert_all_named(&nodes, INSTALL_PREFIX) >= 30);
}

#[gpui::test]
fn every_update_form_control_has_an_accessible_name(cx: &mut TestAppContext) {
    recording(cx);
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
    recording(cx);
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
